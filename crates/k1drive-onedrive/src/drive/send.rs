//! The one way a request leaves [`DriveClient`]: who it is authorised as ([`Auth`], and which
//! token its address then takes, [`TokenOf`]), and what happens when the answer is `429` or
//! `503` ([`Throttle`]).
//!
//! Reads wait here and ask again ([`Throttle::Wait`]). Writes get the answer back
//! ([`Throttle::Return`]) and come back as
//! [`WriteError::Throttled`](super::WriteError::Throttled): every step towards OneDrive
//! of the folder waits. A fragment of an upload session is sent with [`Throttle::Return`] too,
//! once: the step keeps the session, and asks it where it stands at its next try.
//!
//! Each try tells the account's [`Reachability`](k1drive_cloud::reachability::Reachability) how
//! it ended: an answer of any status, or none — the request could not be sent, nothing came back,
//! or the token endpoint did not answer. A request whose body ended because its content could
//! not be read tells it nothing: that is the disk's, not Microsoft's
//! ([`DriveError::PartNotRead`]).
//!
//! Each try is sent with the client of the way its URL's host goes now
//! ([`k1drive_proxy::http_client::HttpClient::client_for`]): a change of the proxy takes the
//! next try the new way. Each try is bounded in time as its call asks ([`Bound`]).

use std::time::{Duration, Instant, SystemTime};

use url::Url;

use super::error::{classify, Detail, Kind, Status};
use super::write::retry_after;
use super::{DriveClient, DriveError};
use k1drive_cloud::reachability::RequestEnd;
use k1drive_cloud::ContentNotRead;
use k1drive_oauth::token::{AuthError, SiteAccess};

/// How long to wait out throttling (`429`, `503`): `Retry-After` when given,
/// capped, and how many answers of that kind to take before giving up.
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    pub attempts: u32,
    pub default_wait: Duration,
    pub max_wait: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self { attempts: 5, default_wait: Duration::from_secs(10), max_wait: Duration::from_secs(300) }
    }
}

/// What a request is authorised by.
#[derive(Debug, Clone, Copy)]
pub(super) enum Auth {
    /// The account's token, from the client's token source. A second `401` is an error.
    Account,
    /// A download address Graph gave: by what its address needs ([`DriveClient::token_of`]).
    Link,
    /// An upload session's address: likewise.
    Session,
}

/// Whose token a request carries. A `401` to one is answered once by dropping that token and
/// asking again with another.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenOf {
    /// None: the address carries its own authorisation, or is of a host that gets no token.
    Nobody,
    /// The account's, for Graph.
    Account,
    /// The one of this SharePoint host.
    Site(String, SiteAccess),
}

impl Auth {
    /// Who did not answer, for the error's text.
    fn service(self) -> &'static str {
        match self {
            Auth::Account => "Microsoft Graph",
            Auth::Link => "OneDrive",
            Auth::Session => "OneDrive's upload service",
        }
    }
}

/// What a `429` or a `503` does to a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Throttle {
    /// Wait as told (`Retry-After`, else the policy's wait; capped) and ask again, up to
    /// the policy's `attempts` answers of that kind. The pool is told of each wait.
    Wait,
    /// The answer goes back to the caller as it is, the pool told of it first.
    Return,
}

/// How long one try of a request may take.
#[derive(Debug, Clone, Copy)]
pub(super) enum Bound {
    /// The whole try, its answer's body read included.
    Whole(Duration),
    /// The answer within this; then each piece of its body, which its reader bounds
    /// (`stalling`, in the parent module). A download may take minutes, but never stalls
    /// this long.
    Stall(Duration),
}

impl DriveClient {
    /// Whose token a request to `url` carries. An address Graph gave gets one in two cases alone:
    /// on a SharePoint host, without an authorisation of its own (`site_address`), that host's;
    /// and on Graph itself, by its origin, the account's: where Graph serves the file
    /// ([`content_url`](Self::content_url)), and in an organization that has Graph give its own
    /// addresses instead of SharePoint's (`UseGraphUrl`). No redirect is followed with it.
    fn token_of(&self, url: &Url, auth: Auth) -> TokenOf {
        let access = match auth {
            Auth::Account => return TokenOf::Account,
            Auth::Link => SiteAccess::Read,
            Auth::Session => SiteAccess::Write,
        };
        if let Some(host) = (self.find_site)(url) {
            return TokenOf::Site(host, access);
        }
        if url.origin() == self.base.origin() {
            return TokenOf::Account;
        }
        TokenOf::Nobody
    }

    /// Sends a request to `url`, built anew by `request` for each try on the client its host
    /// goes through, and bounded as `bound` says. The answer comes back whatever its status,
    /// except for what `auth` and `throttle` take care of here.
    pub(super) async fn send(
        &self,
        url: &Url,
        auth: Auth,
        throttle: Throttle,
        bound: Bound,
        request: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, DriveError> {
        let token_of = self.token_of(url, auth);
        let service = match &token_of {
            TokenOf::Site(..) => "SharePoint",
            TokenOf::Account => Auth::Account.service(),
            TokenOf::Nobody => auth.service(),
        };
        let mut renewed = false;
        let mut throttled = 0;
        loop {
            // A client that cannot be made (the proxy's settings) sent nothing, and passes.
            let client = self
                .http
                .client_for(url)
                .await
                .map_err(|e| DriveError::Transient(format!("cannot make an HTTP client: {}", e.without_url()).into()))?;
            let sent_token = self.token(&token_of).await?;
            let request = match &sent_token {
                Some(token) => request(&client).bearer_auth(token),
                None => request(&client),
            };
            let began = Instant::now();
            let sent = match bound {
                Bound::Whole(limit) => request.timeout(limit).send().await,
                Bound::Stall(limit) => match tokio::time::timeout(limit, request.send()).await {
                    Ok(sent) => sent,
                    Err(_) => {
                        self.reachability.note(RequestEnd::Unanswered { began });
                        return Err(DriveError::Transient(format!("{service} did not answer in {} s", limit.as_secs()).into()));
                    }
                },
            };
            let response = match sent {
                Ok(response) => response,
                Err(e) => {
                    // A body whose content could not be read was given up here, and so was a request that could not be built: neither says whether Microsoft answers.
                    if let Some(why) = ContentNotRead::find_in(&e) {
                        return Err(DriveError::PartNotRead(*why));
                    }
                    if !e.is_builder() {
                        self.reachability.note(RequestEnd::Unanswered { began });
                    }
                    return Err(DriveError::Transient(format!("cannot reach {service}: {}", e.without_url()).into()));
                }
            };
            self.reachability.note(RequestEnd::Answered);
            let status = Status::of(&response);
            match (classify(status, ""), auth, throttle) {
                (Kind::Unauthorized, ..) if !renewed && sent_token.is_some() => {
                    renewed = true;
                    if let Some(token) = &sent_token {
                        self.tokens.reject(token).await;
                    }
                }
                // Not of the session, which stays: the next try asks it where it stands.
                (Kind::Unauthorized, Auth::Session, _) if sent_token.is_some() => {
                    return Err(DriveError::Transient(format!("{service} rejected the access token").into()))
                }
                (Kind::Unauthorized, Auth::Account, _) => {
                    return Err(DriveError::Failed(Detail::answered("Microsoft Graph rejected the access token", status, "")))
                }
                (Kind::Throttled, _, Throttle::Wait) => {
                    throttled += 1;
                    if throttled >= self.retry.attempts {
                        return Err(DriveError::Transient(Detail::answered(
                            format!("{service} kept answering {status}"),
                            status,
                            "",
                        )));
                    }
                    let wait = self.wait_for(&response);
                    self.pool.throttled(Some(wait));
                    tokio::time::sleep(wait).await;
                }
                (Kind::Throttled, _, Throttle::Return) => {
                    self.pool.throttled(retry_after(response.headers(), SystemTime::now()));
                    return Ok(response);
                }
                _ => return Ok(response),
            }
        }
    }

    /// The access token `token_of` says. A token endpoint that does not answer is a try with no
    /// answer (`k1drive_cloud::reachability`).
    async fn token(&self, token_of: &TokenOf) -> Result<Option<String>, DriveError> {
        let began = Instant::now();
        let token = match token_of {
            TokenOf::Nobody => return Ok(None),
            TokenOf::Account => self.tokens.access_token().await,
            TokenOf::Site(host, access) => self.tokens.site_token(host, *access).await,
        };
        token.map(Some).map_err(|error| self.token_not_given(error, began))
    }

    /// What the token is valid for that a reading at `url`, an address of a SharePoint host,
    /// carries; `None` for an address that gets no host's token.
    pub(super) async fn site_token_scope(&self, url: &Url) -> Result<Option<String>, DriveError> {
        let TokenOf::Site(host, _) = self.token_of(url, Auth::Link) else { return Ok(None) };
        let began = Instant::now();
        self.tokens.site_token_scope(&host).await.map(Some).map_err(|error| self.token_not_given(error, began))
    }

    /// The error of a request for which no token was given, asked for at `began`.
    fn token_not_given(&self, error: AuthError, began: Instant) -> DriveError {
        match error {
            AuthError::SignedOut => DriveError::SignedOut,
            AuthError::Locked => DriveError::Transient("the secret storage is locked".into()),
            AuthError::Unreachable(message) => {
                self.reachability.note(RequestEnd::Unanswered { began });
                DriveError::Transient(message.into())
            }
            AuthError::Transient(message) => DriveError::Transient(message.into()),
        }
    }

    /// `Retry-After` in seconds or as an HTTP date, else the default; capped.
    pub(super) fn wait_for(&self, response: &reqwest::Response) -> Duration {
        retry_after(response.headers(), SystemTime::now()).unwrap_or(self.retry.default_wait).min(self.retry.max_wait)
    }
}
