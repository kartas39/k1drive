//! What an account's service is made of in the daemon: the addresses of every service
//! (`ServiceEndpoints`), what an account's drives are opened with (`connect`,
//! `DriveConnection`), and each service's own values of a sign-in (`access_scopes`,
//! `oauth_endpoints`, `redirect_host`). Which services there are is `k1drive-cloud`'s
//! `CloudService`. A sentence that names an account's drive is said through
//! `ForDrive`, here, below every layer, as `Display` is; the sentences are
//! `crate::sentences`'s.
//!
//! **State owned:** the account's one transfer pool and one reachability, in its connection,
//! which every drive opened from it reports into. Made with the connection, or taken from that of
//! another account of the same sign-in (`DriveConnection::sharing`), and never replaced.
//!
//! **Answers for:** the one place each service's crate is named. A drive is a trait, held as
//! `Arc<dyn CloudDrive>`, as the daemon's other seams are (`ContentSource`, `TokenSource`,
//! `SecretStore`): a dynamic call costs nothing next to a request over the network. The service is
//! an enum, `CloudService`, beside `CloudError` so that a sentence can be keyed by both. A closed
//! set: every place a new service must answer is a `match` the compiler names.
//!
//! **Tested without the rest:** by the tests of `config` (the word in `config.toml`), by
//! every test that opens a drive or signs in, and:
// test: a_drive_opened_alone_answers_a_throttled_request_at_once
// test: a_google_drive_opened_alone_answers_a_throttled_request_at_once
// test: two_drives_of_one_connection_share_its_pool_and_its_reachability
// test: each_service_signs_in_at_its_own_addresses_with_its_own_scopes

use std::fmt;
use std::sync::Arc;

use k1drive_cloud::reachability::Reachability;
use k1drive_cloud::transfer_pool::TransferPool;
use k1drive_cloud::{CloudDrive, DriveId};
use k1drive_google_drive::drive_api::{DriveApiClient, RetryPolicy as DriveApiRetryPolicy};
use k1drive_google_drive::GoogleDrive;
use k1drive_oauth::access_scopes::{AccessScopes, ConsentScopes};
use k1drive_oauth::oauth_client::OAuthEndpoints;
use k1drive_oauth::token::TokenSource;
use k1drive_onedrive::drive::{DriveClient, RetryPolicy};
use k1drive_onedrive::OneDrive;
use k1drive_proxy::http_client::HttpClient;
use k1drive_proxy::proxy_setting::ProxySetting;
use tokio::sync::watch;
use url::Url;

pub use k1drive_cloud::{CloudService, DriveKind};

/// A case of trouble whose sentence names the account's drive. Its sentences are
/// `crate::sentences`'s; a layer below it says one through [`said`](ForDrive::said), as it
/// says any other through `Display`.
pub trait ForDrive {
    /// Writes the sentence for an account whose drive is `drive`.
    fn say(&self, f: &mut fmt::Formatter<'_>, drive: DriveKind) -> fmt::Result;

    /// The sentence for an account whose drive is `drive`, as a `Display`.
    fn said(&self, drive: DriveKind) -> Said<'_, Self> {
        Said(self, drive)
    }
}

/// A case's sentence for an account of a drive ([`ForDrive::said`]).
pub struct Said<'a, T: ?Sized>(&'a T, DriveKind);

impl<T: ForDrive + ?Sized> fmt::Display for Said<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.say(f, self.1)
    }
}

/// The addresses of every service. Tests point them at a mock server.
#[derive(Debug, Clone)]
pub struct ServiceEndpoints {
    pub microsoft: k1drive_onedrive::sign_in::Endpoints,
    pub google: k1drive_google_drive::sign_in::Endpoints,
}

impl ServiceEndpoints {
    /// The services' own.
    pub fn real() -> Self {
        Self { microsoft: k1drive_onedrive::sign_in::Endpoints::microsoft(), google: k1drive_google_drive::sign_in::Endpoints::google() }
    }

    /// Every service under `base`, an address ending in `/`: Microsoft's sign-in and Graph
    /// at it, Google's sign-in at `authorize` and `token` under it and its API at it.
    pub fn at(base: &Url) -> Self {
        let under = |path: &str| base.join(path).expect("a relative path");
        Self {
            microsoft: k1drive_onedrive::sign_in::Endpoints { login: base.clone(), graph: base.clone() },
            google: k1drive_google_drive::sign_in::Endpoints { authorization: under("authorize"), token: under("token"), api: base.clone() },
        }
    }
}

/// The connection to the drives of `service` of the account `tokens` are of, through `http`,
/// at its `endpoints`, with a transfer pool and a reachability of its own: the account's.
pub fn connect(service: CloudService, endpoints: &ServiceEndpoints, tokens: Arc<dyn TokenSource>, http: &HttpClient) -> DriveConnection {
    match service {
        CloudService::OneDrive => DriveConnection::new(DriveClient::new(endpoints.microsoft.graph.clone(), tokens, http)),
        CloudService::GoogleDrive => DriveConnection::new(DriveApiClient::new(endpoints.google.api.clone(), tokens, http)),
    }
}

/// What the sign-in of a SharePoint library to be added asks for in each mode, and whether a grant
/// is enough to find one: OneDrive's, the service libraries are of.
pub fn library_search_scopes() -> &'static ConsentScopes {
    &k1drive_onedrive::sign_in::LIBRARY_SEARCH_SCOPES
}

/// What an account of `service` asks for in each mode, and how a granted scope reads; of an
/// account whose drive is a SharePoint library, where `is_library` says so.
pub fn access_scopes(service: CloudService, is_library: bool) -> &'static AccessScopes {
    match service {
        CloudService::OneDrive if is_library => &k1drive_onedrive::sign_in::LIBRARY_ACCESS_SCOPES,
        CloudService::OneDrive => &k1drive_onedrive::sign_in::ACCESS_SCOPES,
        CloudService::GoogleDrive => &k1drive_google_drive::sign_in::ACCESS_SCOPES,
    }
}

/// Where an account of `service` signs in, at `endpoints`; `tenant` is the sign-in address's
/// directory where the service has one (`SignInRule::tenant`), and nothing elsewhere.
pub fn oauth_endpoints(service: CloudService, endpoints: &ServiceEndpoints, tenant: &str) -> OAuthEndpoints {
    match service {
        CloudService::OneDrive => endpoints.microsoft.oauth_endpoints(tenant),
        CloudService::GoogleDrive => endpoints.google.oauth_endpoints(),
    }
}

/// The host the redirect of a sign-in to `service` names, on the loopback listener's port.
pub fn redirect_host(service: CloudService) -> &'static str {
    match service {
        CloudService::OneDrive => k1drive_onedrive::sign_in::REDIRECT_HOST,
        CloudService::GoogleDrive => k1drive_google_drive::sign_in::REDIRECT_HOST,
    }
}

/// The client of an account's service, on the account's tokens.
#[derive(Clone)]
pub enum ServiceClient {
    OneDrive(DriveClient),
    GoogleDrive(DriveApiClient),
}

impl From<DriveClient> for ServiceClient {
    fn from(client: DriveClient) -> Self {
        Self::OneDrive(client)
    }
}

impl From<DriveApiClient> for ServiceClient {
    fn from(client: DriveApiClient) -> Self {
        Self::GoogleDrive(client)
    }
}

/// What an account's drives are opened with: the service's client, on the account's tokens, and the
/// account's hold on the transfer pool and the reachability of its sign-in, which every drive opened
/// from it reports into: Graph throttles an app per user, so a throttle of one holds them all. Cheap
/// to clone; a clone is the same account's, with the same holds.
#[derive(Clone)]
pub struct DriveConnection {
    client: ServiceClient,
    pool: Arc<TransferPool>,
    reachability: Arc<Reachability>,
    /// The SharePoint library that is the account's drive, by the id of its drive
    /// ([`for_library`](Self::for_library)); `None`: the person's own drive.
    library: Option<DriveId>,
}

impl DriveConnection {
    /// The connection of `client`, with a pool and a reachability of its own.
    pub fn new(client: impl Into<ServiceClient>) -> Self {
        Self { client: client.into(), pool: TransferPool::new(k1drive_cloud::transfer_pool::DEFAULT_CEILING), reachability: Reachability::new(), library: None }
    }

    /// This connection on the slots, the throttle and the reachability of `neighbour`, another
    /// account's of the same sign-in: the service throttles a person, whichever of their drives is
    /// asked. The pause, the speed shown and who is told that the service is out of reach stay each
    /// account's own.
    pub fn sharing(self, neighbour: &DriveConnection) -> Self {
        Self { pool: neighbour.pool.for_another_folder(), reachability: neighbour.reachability.for_another_folder(), ..self }
    }

    /// The service's client.
    pub fn client(&self) -> &ServiceClient {
        &self.client
    }

    /// The account's transfer pool: what the folder shows and sets the limits of.
    pub fn pool(&self) -> &Arc<TransferPool> {
        &self.pool
    }

    /// Whether the service answers the account's requests.
    pub fn reachability(&self) -> &Arc<Reachability> {
        &self.reachability
    }

    /// This connection for the SharePoint library whose drive is `drive` (#70), which
    /// [`open`](Self::open) and [`open_alone`](Self::open_alone) open then. A service that has no
    /// libraries (Google Drive) opens its own drive all the same.
    pub fn for_library(self, drive: DriveId) -> Self {
        Self { library: Some(drive), ..self }
    }

    /// What finds the SharePoint sites the person reaches and the document libraries in them,
    /// on the connection's tokens; `None` for a service that has none. A request the service
    /// throttles is answered at once, as [`open_alone`](Self::open_alone)'s.
    pub(crate) fn sharepoint(&self) -> Option<DriveClient> {
        match &self.client {
            ServiceClient::OneDrive(client) => Some(client.clone().with_retry(RetryPolicy { attempts: 1, ..RetryPolicy::default() })),
            ServiceClient::GoogleDrive(_) => None,
        }
    }

    /// The folder's own drive, reporting into the account's pool and reachability: the
    /// account's, or the library the connection is for.
    pub fn open(&self) -> Arc<dyn CloudDrive> {
        match &self.client {
            ServiceClient::OneDrive(client) => Arc::new(self.onedrive(self.reporting(client.clone()))),
            ServiceClient::GoogleDrive(client) => Arc::new(GoogleDrive::new(client.clone().with_pool(Arc::clone(&self.pool)).with_reachability(Arc::clone(&self.reachability)))),
        }
    }

    /// Another drive the account's token reaches, by its id, reporting into the same pool and
    /// reachability as the account's own: a SharePoint library where `kind` says so, else a
    /// person's OneDrive. `None` for a service that opens no drive but the account's own (Google
    /// Drive).
    pub fn open_drive(&self, id: DriveId, kind: DriveKind) -> Option<Arc<dyn CloudDrive>> {
        match &self.client {
            ServiceClient::OneDrive(client) => {
                let client = self.reporting(client.clone().with_drive(id));
                Some(Arc::new(if kind == DriveKind::SharePoint { OneDrive::library(client) } else { OneDrive::new(client) }))
            }
            ServiceClient::GoogleDrive(_) => None,
        }
    }

    /// The account's drive over `client`: the library it is for, else the person's own.
    fn onedrive(&self, client: DriveClient) -> OneDrive {
        match &self.library {
            Some(drive) => OneDrive::library(client.with_drive(drive.clone())),
            None => OneDrive::new(client),
        }
    }

    /// `client`, reporting into the account's pool and reachability.
    fn reporting(&self, client: DriveClient) -> DriveClient {
        client.with_pool(Arc::clone(&self.pool)).with_reachability(Arc::clone(&self.reachability))
    }

    /// The own drive with a transfer pool and a reachability of its own, which nothing else
    /// uses: for the account's own questions (who is signed in, which drive it is, its
    /// quota). A request the service throttles is answered at once, not waited out: the
    /// account page and a sign-in show what came back.
    pub fn open_alone(&self) -> Arc<dyn CloudDrive> {
        match &self.client {
            ServiceClient::OneDrive(client) => Arc::new(self.onedrive(client.clone().with_retry(RetryPolicy { attempts: 1, ..RetryPolicy::default() }))),
            ServiceClient::GoogleDrive(client) => Arc::new(GoogleDrive::new(client.clone().with_retry(DriveApiRetryPolicy { attempts: 1, ..DriveApiRetryPolicy::default() }))),
        }
    }

    /// The changes of the proxy the drive's requests go through.
    pub fn proxy_changes(&self) -> watch::Receiver<ProxySetting> {
        match &self.client {
            ServiceClient::OneDrive(client) => client.http().resolver().changes(),
            ServiceClient::GoogleDrive(client) => client.http().resolver().changes(),
        }
    }
}

#[cfg(test)]
mod tests;
