//! Access tokens for a service's callers: cached, refreshed on demand, one refresh at a time.
//!
//! Beside the account's own token there is one for each SharePoint host its files are served
//! from ([`TokenManager::site_token`]), got with the same refresh token and kept with the
//! account's: what drops that one drops these. Only a refresh of the account's own token says
//! what the account is granted and whether it is signed out.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::access_scopes::AccessScopes;
use crate::oauth_client::{OAuthClient, OAuthError, TokenResponse};
use crate::secret::{SecretError, RefreshTokenStore};

/// Refresh when less than this remains.
const REFRESH_MARGIN: Duration = Duration::from_secs(5 * 60);

pub const SESSION_EXPIRED: &str = "Session expired. Sign in again.";
/// What an account is signed out with when not even reading its files is allowed any more.
pub const ACCESS_WITHDRAWN: &str = "Access was withdrawn. Sign in again to allow it.";
pub const STORE_LOCKED: &str = "Secret storage is locked.";

/// What a refresh that fails says to the account it is for: the daemon's account state.
pub trait RefreshReport: Send + Sync {
    /// The refresh could not be made, and the user should know why. The account stays signed
    /// in.
    fn failed(&self, message: &str);
    /// The refresh token is no longer valid, or nothing is allowed with it any more: the account
    /// is signed out, and `message` says why.
    fn signed_out(&self, message: &str);
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("signed out")]
    SignedOut,
    #[error("secret storage is locked")]
    Locked,
    /// The service's token endpoint did not answer (`OAuthError::Unreachable`).
    #[error("{0}")]
    Unreachable(String),
    #[error("{0}")]
    Transient(String),
}

#[derive(Clone)]
struct Cached {
    token: String,
    expires_at: Instant,
    /// What the token is valid for ([`TokenResponse::granted`]).
    scope: String,
    /// What was asked for when it was obtained. A token asked for under another scope than
    /// the one installed now is stale: the account changed mode since, and a read-write
    /// token must not serve a read-only account for the rest of its hour.
    asked: &'static str,
}

impl Cached {
    fn from_response(response: &TokenResponse, asked: &'static str) -> Self {
        Self {
            token: response.access_token.clone(),
            expires_at: Instant::now() + Duration::from_secs(response.expires_in),
            scope: response.granted(asked),
            asked,
        }
    }

    fn fresh(&self) -> bool {
        self.expires_at > Instant::now() + REFRESH_MARGIN
    }
}

/// Told, after every refresh of the account's token, what was asked for and what the token
/// is valid for (`AccountService` keeps it).
pub type GrantedHook = Arc<dyn Fn(&'static str, &str) + Send + Sync>;

/// The access tokens kept between refreshes.
#[derive(Default)]
struct Slots {
    /// The account's own token: what `access_token` hands out.
    own: Option<Cached>,
    /// A read-write account's read-only token (`read_only_token`), kept apart: `access_token`
    /// never hands it out.
    read_only: Option<Cached>,
    /// The tokens for SharePoint hosts, by host (`site_token`): `access_token` never hands
    /// one out. `asked` is what the account's own token was asked for then.
    sites: HashMap<String, Cached>,
}

/// What a request with a SharePoint host's token does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteAccess {
    /// It reads a file.
    Read,
    /// It is of an upload.
    Write,
}

/// Why a refresh gave no token.
enum RefreshFailure {
    /// No answer of the service's says it.
    Auth(AuthError),
    /// The service refused it.
    Refused(OAuthError),
}

impl RefreshFailure {
    /// The failure of a refresh with `oauth` that is not of the account's own token, for `what`:
    /// it says nothing of the account's sign-in.
    fn not_given(self, oauth: &OAuthClient, what: &str) -> AuthError {
        match self {
            RefreshFailure::Auth(error) => error,
            RefreshFailure::Refused(OAuthError::Unreachable(message)) => AuthError::Unreachable(message),
            RefreshFailure::Refused(error) => AuthError::Transient(format!("{} gave no {what}: {error}", oauth.endpoints().issuer)),
        }
    }
}

/// Why a refresh of the account's own token gave none, what follows for the account done.
enum RefreshRefusal {
    Auth(AuthError),
    /// What was asked for is not allowed ([`OAuthError::ConsentRequired`]): the caller's to act on.
    ConsentRequired(String),
}

pub struct TokenManager {
    secrets: Arc<dyn RefreshTokenStore>,
    /// The service's scopes: what a read-only account asks for, and what a granted scope says.
    scopes: &'static AccessScopes,
    state: Box<dyn RefreshReport>,
    /// The client every refresh uses, of the account's app registration; `None` until one is
    /// set. Its scope is what every refresh asks for: the account's mode's (`set_scope`).
    oauth: std::sync::Mutex<Option<OAuthClient>>,
    /// Whether the account's mode lets it change files, told with the scope (`set_scope`): a
    /// scope that writes does not say so, for a read-only account may have been granted no other.
    is_read_write: std::sync::atomic::AtomicBool,
    /// Held across a refresh, so concurrent callers wait for it instead of refreshing again,
    /// and across everything that changes the stored refresh token. A fresh cached token is
    /// handed out without it.
    refreshing: tokio::sync::Mutex<()>,
    /// Never held across an `await`. Taken after `refreshing` where both are held.
    cached: std::sync::Mutex<Slots>,
    /// Called, with the refresh lock held, after every refresh of the account's token.
    on_granted: std::sync::Mutex<Option<GrantedHook>>,
}

impl TokenManager {
    pub fn new(secrets: Arc<dyn RefreshTokenStore>, state: impl RefreshReport + 'static, scopes: &'static AccessScopes) -> Self {
        Self {
            secrets,
            scopes,
            state: Box::new(state),
            oauth: std::sync::Mutex::new(None),
            is_read_write: std::sync::atomic::AtomicBool::new(false),
            refreshing: tokio::sync::Mutex::new(()),
            cached: std::sync::Mutex::new(Slots::default()),
            on_granted: std::sync::Mutex::new(None),
        }
    }

    pub fn set_oauth(&self, oauth: Option<OAuthClient>) {
        *crate::lock(&self.oauth) = oauth;
    }

    /// The installed client asks for `scope` from now on: what the account's mode needs, which
    /// is read-write where `is_read_write` says so. Its app registration stays; only
    /// [`replace_client`](Self::replace_client) changes that.
    pub fn set_scope(&self, scope: &'static str, is_read_write: bool) {
        self.is_read_write.store(is_read_write, std::sync::atomic::Ordering::SeqCst);
        let mut oauth = crate::lock(&self.oauth);
        *oauth = oauth.take().map(|client| client.with_scope(scope));
    }

    /// What each refreshed token turns out to be valid for is told to `hook`. It runs with
    /// the refresh lock held: it must not ask for a token.
    pub fn set_on_granted(&self, hook: GrantedHook) {
        *crate::lock(&self.on_granted) = Some(hook);
    }

    /// What a refresh asks for now: the installed client's scope, read-only without one.
    fn asked(&self) -> &'static str {
        crate::lock(&self.oauth).as_ref().map_or(self.scopes.read_only, OAuthClient::scope)
    }

    /// Caches the access token obtained at sign-in, as asked for with what a refresh asks
    /// for now: valid for what its response says or, when it says nothing, for that.
    #[cfg(any(test, feature = "testing"))]
    pub async fn seed(&self, response: &TokenResponse) {
        self.seed_as(response, self.asked()).await;
    }

    /// Caches `response`'s access token, obtained by asking for `asked`, as the account's
    /// own. The other tokens kept from before are dropped with the token it replaces.
    pub async fn seed_as(&self, response: &TokenResponse, asked: &'static str) {
        let _refreshing = self.refreshing.lock().await;
        self.set_own(response, asked);
    }

    fn set_own(&self, response: &TokenResponse, asked: &'static str) {
        *crate::lock(&self.cached) = Slots { own: Some(Cached::from_response(response, asked)), ..Slots::default() };
    }

    fn clear(&self) {
        *crate::lock(&self.cached) = Slots::default();
    }

    /// The account's own cached token and its scope, if it is fresh and was asked for under
    /// `asked`.
    fn fresh_own(&self, asked: &'static str) -> Option<(String, String)> {
        let slots = crate::lock(&self.cached);
        slots.own.as_ref().filter(|c| c.fresh() && c.asked == asked).map(|c| (c.token.clone(), c.scope.clone()))
    }

    /// A cached token that can change nothing, if there is a fresh one: the account's own
    /// when it is read-only, otherwise the one kept for `read_only_token`.
    fn fresh_read_only(&self) -> Option<String> {
        let slots = crate::lock(&self.cached);
        let usable = |c: &&Cached| c.fresh() && (self.scopes.is_read_only)(&c.scope);
        let found = slots.own.as_ref().filter(usable).or(slots.read_only.as_ref().filter(usable));
        found.map(|c| c.token.clone())
    }

    /// Runs `commit` with the refresh lock held, and caches `response`'s token (obtained by
    /// asking for `asked`) once it succeeds. No refresh can start in between: one
    /// that asked for the scope installed before the commit would record its narrower grant
    /// over the one `commit` records. `commit` must not ask for a token.
    pub async fn commit_as<R, E>(
        &self,
        response: &TokenResponse,
        asked: &'static str,
        commit: impl FnOnce() -> Result<R, E>,
    ) -> Result<R, E> {
        let _refreshing = self.refreshing.lock().await;
        let committed = commit()?;
        self.set_own(response, asked);
        Ok(committed)
    }

    /// The account's app registration changes to `oauth`'s, with the refresh token and the
    /// tokens (`response`) of a sign-in made with it, all under the refresh lock, so that no
    /// refresh runs with a refresh token of one registration and the client of another: first
    /// `write` (the caller's record of the new registration), then `oauth`'s client secret
    /// stored where it has one, then `refresh_token`, then `oauth` installed without its
    /// secret, which every refresh reads from the store, and `response`'s token cached as asked
    /// for with its scope. When the store fails, `undo` takes back what `write` did, the
    /// secret before is stored back, and the old client and its token stay. `write` and `undo`
    /// must not ask for a token.
    pub async fn replace_client<R, E: From<SecretError>>(
        &self,
        oauth: OAuthClient,
        refresh_token: &str,
        response: &TokenResponse,
        write: impl FnOnce() -> Result<R, E>,
        undo: impl FnOnce(&R),
    ) -> Result<R, E> {
        let _refreshing = self.refreshing.lock().await;
        let written = write()?;
        let (client_secret, oauth) = oauth.take_client_secret();
        let secret_before = match &client_secret {
            Some(secret) => {
                let stored = match self.secrets.load_client_secret().await {
                    Ok(before) => self.secrets.store_client_secret(secret).await.map(|()| before),
                    Err(e) => Err(e),
                };
                match stored {
                    Ok(before) => before,
                    Err(e) => {
                        undo(&written);
                        return Err(e.into());
                    }
                }
            }
            None => None,
        };
        if let Err(e) = self.secrets.store(refresh_token).await {
            if client_secret.is_some() {
                let back = match &secret_before {
                    Some(before) => self.secrets.store_client_secret(before).await,
                    None => self.secrets.delete_client_secret().await,
                };
                if let Err(back) = back {
                    tracing::error!("the client secret before cannot be stored back: {back}");
                }
            }
            undo(&written);
            return Err(e.into());
        }
        let asked = oauth.scope();
        *crate::lock(&self.oauth) = Some(oauth);
        self.set_own(response, asked);
        Ok(written)
    }

    /// Drops the cached access tokens, forcing the next call to refresh: when the account
    /// turns read-only, to drop a token that can write, and for a rejected token by
    /// [`reject`](Self::reject), e.g. after the daemon was suspended past the token's lifetime.
    /// It does not wait for a refresh under way. After a 401 the token that one caches is newer
    /// than the rejected one. After a turn to read-only it may be one that can write, asked for
    /// before the read-only client was installed: its `asked` says so, and it is not handed
    /// out, here (`fresh_own`) or as a read-only token (`fresh_read_only`).
    pub async fn invalidate(&self) {
        self.clear();
    }

    /// The service rejected `token` (a 401): the cached tokens are dropped, as by
    /// [`invalidate`](Self::invalidate), while one of them is still `token`. Requests sent at
    /// once with one token are each rejected: the first that renews it leaves the renewed
    /// one cached, and a later answer to the old token does not drop it. A SharePoint host's
    /// token is dropped alone: the host's refusal says nothing of the others.
    pub async fn reject(&self, token: &str) {
        // One lock for the look and the drop: a renewal between them would be dropped.
        let mut slots = crate::lock(&self.cached);
        if [&slots.own, &slots.read_only].into_iter().flatten().any(|cached| cached.token == token) {
            *slots = Slots::default();
        }
        slots.sites.retain(|_, cached| cached.token != token);
    }

    /// Deletes the stored refresh token and clears the cached access tokens, holding the
    /// refresh lock across both so that an in-flight refresh (which holds the same lock
    /// while it stores a rotated refresh token) always commits before this deletes it,
    /// never after.
    pub async fn forget(&self) -> Result<(), SecretError> {
        let _refreshing = self.refreshing.lock().await;
        self.secrets.delete().await?;
        self.clear();
        Ok(())
    }

    /// Clears the cached access tokens and leaves the stored refresh token where it is, for
    /// the caller to delete: once an in-flight refresh has stored its rotated token, as
    /// [`forget`](Self::forget) waits for it. The refresh lock is returned: until the caller
    /// drops it, no refresh starts, so none reads the token from one secret store and stores
    /// its rotated one in another while the caller changes which one is in use.
    pub async fn forget_cached(&self) -> tokio::sync::MutexGuard<'_, ()> {
        let refreshing = self.refreshing.lock().await;
        self.clear();
        refreshing
    }

    pub async fn access_token(&self) -> Result<String, AuthError> {
        self.access_token_and_scope().await.map(|(token, _)| token)
    }

    /// The account's access token, and what it is valid for. A cached token is used only if
    /// it was asked for under the scope installed now: after a switch, or a
    /// downgrade, to read-only, the next call refreshes down to `Files.Read`, or to what was
    /// allowed in its place ([`instead_of_reading`](Self::instead_of_reading)).
    pub async fn access_token_and_scope(&self) -> Result<(String, String), AuthError> {
        if let Some(own) = self.fresh_own(self.asked()) {
            return Ok(own);
        }
        let _refreshing = self.refreshing.lock().await;
        // Whoever held the lock may have refreshed it, or changed what is asked for.
        if let Some(own) = self.fresh_own(self.asked()) {
            return Ok(own);
        }
        self.refresh_own().await
    }

    /// A fresh access token in place of a good one, for what the person allowed since that one came:
    /// the other tokens kept, a SharePoint host's among them, are from before it too and go. With no
    /// answer the ones kept stay, as good as they were.
    pub async fn renew(&self) -> Result<(), AuthError> {
        let _refreshing = self.refreshing.lock().await;
        self.refresh_own().await?;
        let mut slots = crate::lock(&self.cached);
        *slots = Slots { own: slots.own.take(), ..Slots::default() };
        Ok(())
    }

    /// The account's own token refreshed and kept, under the refresh lock, which the caller holds.
    async fn refresh_own(&self) -> Result<(String, String), AuthError> {
        loop {
            let oauth = crate::lock(&self.oauth).clone().ok_or(AuthError::SignedOut)?;
            let installed = oauth.scope();
            let (asked, answer) = match (self.refresh_with(&oauth).await, self.instead_of_reading(installed)) {
                (Err(RefreshRefusal::ConsentRequired(_)), Some(wider)) => (wider, self.refresh_with(&oauth.with_scope(wider)).await),
                (answer, _) => (installed, answer),
            };
            match answer {
                Ok((response, granted)) => {
                    // Kept as the account's for the scope installed, whichever was asked.
                    crate::lock(&self.cached).own = Some(Cached { asked: installed, ..Cached::from_response(&response, asked) });
                    self.tell_granted(asked, &granted);
                    return Ok((response.access_token, granted));
                }
                Err(RefreshRefusal::ConsentRequired(why)) => self.narrow_scope(installed, &why)?,
                Err(RefreshRefusal::Auth(error)) => return Err(error),
            }
        }
    }

    /// What is asked where `asked`, the scope that only reads, is not allowed: the one that also
    /// changes files. Microsoft takes no permission for another it is wider than: an account added
    /// for two-way sync allowed `Files.ReadWrite` alone, and `Files.Read` may then be refused, as
    /// `Files.Read.All` is beside `Files.ReadWrite.All` (measured on a test tenant, 2026-12-27). Asked
    /// second, so that an account that did allow reading keeps a token that cannot write. With this
    /// one the account's mode alone keeps it from writing. `None` for any other scope.
    fn instead_of_reading(&self, asked: &str) -> Option<&'static str> {
        (asked == self.scopes.read_only).then_some(self.scopes.read_write)
    }

    /// The scope a refresh `asked` for is not allowed any more, as `why` says, and the refresh
    /// token is good still. The account is told that the next narrower one is what it is granted,
    /// so that its next refresh asks for that. Where there is none, not even reading is allowed:
    /// the account is signed out, and its refresh token stays, for access may be given back.
    fn narrow_scope(&self, asked: &'static str, why: &str) -> Result<(), AuthError> {
        tracing::warn!("a token for {asked:?} is refused, for it is not allowed any more: {why}");
        if let Some(narrower) = self.scopes.narrower(asked) {
            self.tell_granted(asked, narrower);
            if self.asked() != asked {
                return Ok(());
            }
        }
        self.clear();
        self.state.signed_out(ACCESS_WITHDRAWN);
        Err(AuthError::SignedOut)
    }

    /// The hook is told that a token asked for with `asked` is `granted`.
    fn tell_granted(&self, asked: &'static str, granted: &str) {
        let hook = crate::lock(&self.on_granted).clone();
        if let Some(hook) = hook {
            hook(asked, granted);
        }
    }

    /// An access token that can change nothing (`docs/developing.md`, "Exporting an access
    /// token"): `TokenExport.ReadOnly`'s, whatever the account's mode. The account's own token when
    /// it is read-only already; otherwise one obtained by a refresh that asks for the read-only
    /// scope only, kept apart from the
    /// account's own, which stays what it was and is handed out meanwhile, and kept while it is
    /// fresh. Refused if the service answers with more than that, or was never allowed that scope.
    pub async fn read_only_token(&self) -> Result<String, AuthError> {
        let read_only = self.scopes.read_only;
        if self.asked() == read_only {
            // A read-only account: its own token, refreshed and cached as usual, is the one.
            let (token, scope) = self.access_token_and_scope().await?;
            if (self.scopes.is_read_only)(&scope) {
                return Ok(token);
            }
        }
        if let Some(token) = self.fresh_read_only() {
            return Ok(token);
        }
        let _refreshing = self.refreshing.lock().await;
        if let Some(token) = self.fresh_read_only() {
            return Ok(token);
        }
        let oauth = crate::lock(&self.oauth).clone().ok_or(AuthError::SignedOut)?.with_scope(read_only);
        // One that is not allowed says nothing of the account's own token.
        let (response, granted) = self.refresh_with(&oauth).await.map_err(|refusal| match refusal {
            RefreshRefusal::Auth(error) => error,
            RefreshRefusal::ConsentRequired(why) => AuthError::Transient(format!("{} gives no read-only token: {why}", oauth.endpoints().issuer)),
        })?;
        if !(self.scopes.is_read_only)(&granted) {
            return Err(AuthError::Transient(format!(
                "{} answered a request for a read-only token with one valid for {granted:?}; it is not handed out",
                oauth.endpoints().issuer
            )));
        }
        crate::lock(&self.cached).read_only = Some(Cached::from_response(&response, read_only));
        Ok(response.access_token)
    }

    /// A token for the SharePoint host `host` (`contoso.sharepoint.com`), whose addresses are
    /// asked with one of its own. It is got by a refresh that asks for all the account was ever
    /// granted there (`.default`): a narrower scope is refused, for the consent was given for
    /// Graph alone. So a read-only account's may be able to write (limitations log F66), and
    /// for [`SiteAccess::Write`] such an account is refused one. A host that gives none, as
    /// another organization's may, is a request that failed: it signs nobody out, and what the
    /// answer says is granted is told to nobody.
    pub async fn site_token(&self, host: &str, access: SiteAccess) -> Result<String, AuthError> {
        self.cached_site_token(host, access).await.map(|cached| cached.token)
    }

    /// What the token [`site_token`](Self::site_token) gives to read at `host` is valid for, as the
    /// answer it came with says: all the account was ever granted there.
    pub async fn site_token_scope(&self, host: &str) -> Result<String, AuthError> {
        self.cached_site_token(host, SiteAccess::Read).await.map(|cached| cached.scope)
    }

    async fn cached_site_token(&self, host: &str, access: SiteAccess) -> Result<Cached, AuthError> {
        let fresh = |asked: &'static str| {
            let slots = crate::lock(&self.cached);
            slots.sites.get(host).filter(|c| c.fresh() && c.asked == asked).cloned()
        };
        let check = || match access {
            SiteAccess::Write if !self.is_read_write.load(std::sync::atomic::Ordering::SeqCst) => Err(AuthError::Transient(format!("the account is read-only: nothing is sent to {host}"))),
            _ => Ok(()),
        };
        check()?;
        if let Some(token) = fresh(self.asked()) {
            return Ok(token);
        }
        let _refreshing = self.refreshing.lock().await;
        // As for the account's own: the token may be there by now, or the mode another.
        let oauth = crate::lock(&self.oauth).clone().ok_or(AuthError::SignedOut)?;
        check()?;
        let asked = oauth.scope();
        if let Some(token) = fresh(asked) {
            return Ok(token);
        }
        let response = self.request_refresh(&oauth, &format!("https://{host}/.default")).await.map_err(|failure| failure.not_given(&oauth, &format!("token for {host}")))?;
        let cached = Cached::from_response(&response, asked);
        crate::lock(&self.cached).sites.insert(host.to_owned(), cached.clone());
        Ok(cached)
    }

    /// A sign-in for another account of the same person and app registration: the tokens of a
    /// refresh with this account's refresh token, which asks for what this account's own do. The
    /// refresh token that comes is the other's to keep, and this account keeps the one it has:
    /// Microsoft leaves both good. `scope` says what the tokens are valid for. A refresh that gives
    /// none signs nobody out, and what it says is granted is told to nobody.
    pub async fn sign_in_for_another(&self) -> Result<TokenResponse, AuthError> {
        let _refreshing = self.refreshing.lock().await;
        let oauth = crate::lock(&self.oauth).clone().ok_or(AuthError::SignedOut)?;
        let (asked, answer) = match (self.send_refresh(&oauth, oauth.scope()).await, self.instead_of_reading(oauth.scope())) {
            (Err(RefreshFailure::Refused(OAuthError::ConsentRequired(_))), Some(wider)) => (wider, self.send_refresh(&oauth, wider).await),
            (answer, _) => (oauth.scope(), answer),
        };
        given_sign_in(&oauth, asked, answer, "sign-in for another drive")
    }

    /// The account's own sign-in for `scope`, with no page to open: the tokens of a refresh that
    /// asks for it. What the person allowed before is given, what they did not is refused, so the
    /// answer needs no list of what they allowed. The refresh token that comes is the caller's to
    /// store; the account keeps the one it has meanwhile, and Microsoft leaves both good. A
    /// refusal signs nobody out, and is told to nobody.
    pub async fn sign_in_as_allowed(&self, scope: &'static str) -> Result<TokenResponse, AuthError> {
        let _refreshing = self.refreshing.lock().await;
        let oauth = crate::lock(&self.oauth).clone().ok_or(AuthError::SignedOut)?;
        let answer = self.send_refresh(&oauth, scope).await;
        given_sign_in(&oauth, scope, answer, "sign-in with no page")
    }

    /// One refresh of a token of the account's own with `oauth`, under the refresh lock, which
    /// the caller holds ([`request_refresh`](Self::request_refresh)), and an `invalid_grant`
    /// turned into a sign-out; a scope that is not allowed is left to the caller. The response
    /// and what its token is valid for; the cache itself is the caller's to fill.
    async fn refresh_with(&self, oauth: &OAuthClient) -> Result<(TokenResponse, String), RefreshRefusal> {
        let error = match self.request_refresh(oauth, oauth.scope()).await {
            Ok(response) => {
                let granted = response.granted(oauth.scope());
                return Ok((response, granted));
            }
            Err(RefreshFailure::Refused(OAuthError::ConsentRequired(why))) => return Err(RefreshRefusal::ConsentRequired(why)),
            Err(RefreshFailure::Auth(error)) => error,
            Err(RefreshFailure::Refused(OAuthError::InvalidGrant(_))) => {
                if let Err(e) = self.secrets.delete().await {
                    tracing::warn!("cannot delete the stored refresh token after an invalid grant: {e}");
                }
                self.clear();
                self.state.signed_out(SESSION_EXPIRED);
                AuthError::SignedOut
            }
            Err(RefreshFailure::Refused(OAuthError::Rejected { error, description })) => {
                let message = format!("{} rejected the token refresh: {error}: {description}", oauth.endpoints().issuer);
                self.state.failed(&message);
                AuthError::Transient(message)
            }
            Err(RefreshFailure::Refused(OAuthError::Unreachable(message))) => AuthError::Unreachable(message),
            Err(RefreshFailure::Refused(OAuthError::Transient(message))) => AuthError::Transient(message),
        };
        Err(RefreshRefusal::Auth(error))
    }

    /// The request of a refresh for `scope` with `oauth` and the stored refresh token, the
    /// rotated one stored. The caller holds the refresh lock.
    async fn request_refresh(&self, oauth: &OAuthClient, scope: &str) -> Result<TokenResponse, RefreshFailure> {
        let (refresh_token, response) = self.send_refresh(oauth, scope).await?;
        if let Some(rotated) = response.refresh_token.as_deref().filter(|rotated| *rotated != refresh_token) {
            // A rotated refresh token keeps the grant of the one it replaces (RFC 6749 §6),
            // whatever this refresh asked for.
            self.secrets.store(rotated).await.map_err(secret_failure)?;
        }
        Ok(response)
    }

    /// The request of a refresh for `scope` with `oauth`: the stored refresh token it was sent
    /// with, which stays the one stored, and the answer. The caller holds the refresh lock.
    async fn send_refresh(&self, oauth: &OAuthClient, scope: &str) -> Result<(String, TokenResponse), RefreshFailure> {
        let locked = || {
            self.state.failed(STORE_LOCKED);
            RefreshFailure::Auth(AuthError::Locked)
        };
        let refresh_token = match self.secrets.load().await {
            Ok(Some(token)) => token,
            Ok(None) => return Err(RefreshFailure::Auth(AuthError::SignedOut)),
            Err(SecretError::Locked) => return Err(locked()),
            Err(e) => return Err(secret_failure(e)),
        };
        // The app registration's secret, where its service has one: read with the token, kept
        // nowhere else.
        let with_secret;
        let oauth = match self.secrets.load_client_secret().await {
            Ok(Some(secret)) => {
                with_secret = oauth.clone().with_client_secret(secret);
                &with_secret
            }
            Ok(None) => oauth,
            Err(SecretError::Locked) => return Err(locked()),
            Err(e) => return Err(secret_failure(e)),
        };
        let response = oauth.refresh_for(&refresh_token, scope).await.map_err(RefreshFailure::Refused)?;
        Ok((refresh_token, response))
    }
}

/// The tokens of a sign-in made of `answer`, a refresh's that asked for `asked`: with a refresh
/// token of their own, and `scope` what they are valid for. `what` names it where it is not given.
fn given_sign_in(oauth: &OAuthClient, asked: &str, answer: Result<(String, TokenResponse), RefreshFailure>, what: &str) -> Result<TokenResponse, AuthError> {
    let (_, response) = answer.map_err(|failure| failure.not_given(oauth, what))?;
    if response.refresh_token.is_none() {
        return Err(AuthError::Transient(format!("{} gave no refresh token with the {what}", oauth.endpoints().issuer)));
    }
    Ok(TokenResponse { scope: Some(response.granted(asked)), ..response })
}

/// A secret store that did not read or keep a secret of a refresh.
fn secret_failure(error: SecretError) -> RefreshFailure {
    RefreshFailure::Auth(AuthError::Transient(error.to_string()))
}

/// What a caller of the service needs from the account: a current access token, and a
/// way to say the one it got was refused. `TokenManager` in the daemon; a
/// fixed token in the VM suite and in tests.
#[async_trait::async_trait]
pub trait TokenSource: Send + Sync {
    async fn access_token(&self) -> Result<String, AuthError>;
    /// The service refused `token`, one `access_token` gave: the next is another, unless a
    /// request that ran beside it had it renewed already. One `site_token` gave, likewise.
    async fn reject(&self, token: &str);
    /// A token for the SharePoint host `host`. A source of one token has none.
    async fn site_token(&self, host: &str, _access: SiteAccess) -> Result<String, AuthError> {
        Err(AuthError::Transient(format!("there is no token for {host}")))
    }
    /// What the token `site_token` gives to read at `host` is valid for.
    async fn site_token_scope(&self, host: &str) -> Result<String, AuthError> {
        Err(AuthError::Transient(format!("there is no token for {host}")))
    }
}

#[async_trait::async_trait]
impl TokenSource for TokenManager {
    async fn access_token(&self) -> Result<String, AuthError> {
        TokenManager::access_token(self).await
    }

    async fn reject(&self, token: &str) {
        TokenManager::reject(self, token).await
    }

    async fn site_token(&self, host: &str, access: SiteAccess) -> Result<String, AuthError> {
        TokenManager::site_token(self, host, access).await
    }

    async fn site_token_scope(&self, host: &str) -> Result<String, AuthError> {
        TokenManager::site_token_scope(self, host).await
    }
}

/// A token handed in from outside — the short-lived read-only token the VM
/// suite runs with. It cannot be refreshed: once refused, it is signed out.
pub struct StaticToken {
    token: String,
    refused: std::sync::atomic::AtomicBool,
}

impl StaticToken {
    pub fn new(token: impl Into<String>) -> Self {
        Self { token: token.into(), refused: std::sync::atomic::AtomicBool::new(false) }
    }
}

#[async_trait::async_trait]
impl TokenSource for StaticToken {
    async fn access_token(&self) -> Result<String, AuthError> {
        if self.refused.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(AuthError::SignedOut);
        }
        Ok(self.token.clone())
    }

    async fn reject(&self, _token: &str) {
        self.refused.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests;
