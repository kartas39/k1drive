//! A SharePoint document library made an account of its own (#70). It begins with a sign-in, whose
//! person reaches the library: with no browser where an account of theirs is here and may look for
//! libraries already, else in the browser or with a device code, as any new account's
//! (`sign_in`). Once it went through it is kept ([`LibrarySearch`]): the sites and their libraries
//! are found with it, and the library chosen becomes an account that is signed in with it, with the
//! library as its drive. From then on it is an account as any other.
//!
//! **State owned:** none; the sign-in kept is `SignIns`'s.
//!
//! **Tested without the rest:** in `tests/libraries.rs`, over the bus.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use k1drive_oauth::token::StaticToken;
use k1drive_onedrive::drive::sharepoint::{Found, Library, Site};
use k1drive_onedrive::drive::{DriveClient, DriveError};
use zbus::{Connection, OwnedObjectPath};

use super::sign_in::SignInPurpose;
use super::{AccountManager, ManagerError};
use crate::account::account_trouble::SignInFailure;
use crate::account::attempt::{Attempt, BrowserAttempt, DeviceCodeAttempt, SignedIn, UserCode};
use crate::account::{NewAccountAccess, NewAccountRegistration, NewLibrary, Refused};
use crate::cloud_service::{access_scopes, connect, library_search_scopes, CloudService, DriveKind, ForDrive};
use crate::config::{AppRegistration, LibraryConfig, Mode};

/// What a call with the number of no sign-in kept is refused with: it was cancelled, another
/// began, its library is added, or its token works no longer.
const NOT_KEPT: &str = "this sign-in is over: start adding the library again";

/// Whose sign-in a library is to be found with.
pub(crate) enum LibraryPerson {
    /// That of the account here.
    Account(OwnedObjectPath),
    /// Whoever signs in, with this app registration.
    Anyone(AppRegistration),
}

/// A sign-in that went through and waits for its library. In memory alone, and only as long as its
/// first access token works: nothing refreshes it.
pub(super) struct LibrarySearch {
    pub(super) number: u32,
    signed_in: SignedIn,
    since: Instant,
    registration: AppRegistration,
    /// The mode the library is to be synced in.
    mode: Mode,
    /// Finds the sites and the libraries, on the sign-in's access token.
    client: DriveClient,
}

impl LibrarySearch {
    /// How many seconds its access token still works for.
    fn expires_in(&self) -> u64 {
        self.signed_in.tokens.expires_in.saturating_sub(self.since.elapsed().as_secs())
    }
}

/// How a sign-in for a library begins.
enum Beginning {
    /// It went through at once, with this number.
    Ready(u32),
    /// The person has to sign in, with this app registration, as the one with this email where it
    /// is known.
    Ask { registration: AppRegistration, email: Option<String> },
}

/// A sign-in for a library in `mode`, which asked for `asked`, as far as it is of use to one: `Err`
/// where finding libraries was not allowed, or no answer came, which an administrator who has to
/// approve K1Drive first explains.
pub(super) fn check_library_sign_in(signed_in: Result<SignedIn, SignInFailure>, asked: &str, mode: Mode) -> Result<SignedIn, SignInFailure> {
    match signed_in {
        Ok(signed_in) if finds_libraries(&signed_in, asked, mode) => Ok(signed_in),
        Ok(_) | Err(SignInFailure::AccessDenied | SignInFailure::DeviceCodeDeclined) => Err(SignInFailure::LibrariesNotAllowed),
        Err(SignInFailure::BrowserTimedOut | SignInFailure::DeviceCodeExpired) => Err(SignInFailure::LibrariesTimedOut),
        Err(why) => Err(why),
    }
}

fn finds_libraries(signed_in: &SignedIn, asked: &str, mode: Mode) -> bool {
    (library_search_scopes().is_granted)(&signed_in.tokens.granted(asked), mode == Mode::ReadWrite)
}

/// What a sign-in for a library to be synced in `mode` asks for.
fn library_search_access(mode: Mode) -> NewAccountAccess {
    NewAccountAccess { scope: library_search_scopes().for_mode(mode == Mode::ReadWrite), mode }
}

/// Why sites or libraries could not be listed.
fn not_listed(error: DriveError) -> ManagerError {
    ManagerError::Failed(format!("cannot list the SharePoint libraries: {error}"))
}

impl AccountManager {
    /// `Accounts.SignInForLibrary`: a sign-in of `person` for a library to be synced in `mode`: its
    /// number, and the URL to open, `None` where none is needed and the sign-in went through.
    pub(crate) async fn sign_in_for_library(self: &Arc<Self>, connection: &Connection, person: LibraryPerson, mode: Mode) -> Result<(u32, Option<String>), ManagerError> {
        let (registration, email) = match self.begin_for_library(person, mode).await? {
            Beginning::Ready(number) => return Ok((number, None)),
            Beginning::Ask { registration, email } => (registration, email),
        };
        let start = async move |oauth| {
            let browser = BrowserAttempt::bind(oauth, CloudService::OneDrive).await?;
            let url = match &email {
                Some(email) => browser.pinned_url(email),
                None => browser.picker_url(),
            };
            Ok((Attempt::from(browser), url))
        };
        let (number, url) = self.start_sign_in(connection, NewAccountRegistration::onedrive(registration), SignInPurpose::Library, library_search_access(mode), start).await?;
        Ok((number, Some(url)))
    }

    /// `Accounts.SignInForLibraryWithDeviceCode`: [`sign_in_for_library`](Self::sign_in_for_library)
    /// with a device code, `None` where none is needed.
    pub(crate) async fn sign_in_for_library_with_device_code(
        self: &Arc<Self>,
        connection: &Connection,
        person: LibraryPerson,
        mode: Mode,
    ) -> Result<(u32, Option<UserCode>), ManagerError> {
        let registration = match self.begin_for_library(person, mode).await? {
            Beginning::Ready(number) => return Ok((number, None)),
            Beginning::Ask { registration, .. } => registration,
        };
        let start = async |oauth| {
            let attempt = DeviceCodeAttempt::request(oauth).await?;
            let code = attempt.user_code();
            Ok((Attempt::from(attempt), code))
        };
        let (number, code) = self.start_sign_in(connection, NewAccountRegistration::onedrive(registration), SignInPurpose::Library, library_search_access(mode), start).await?;
        Ok((number, Some(code)))
    }

    /// Whether a sign-in of `person` needs them. An account's own refresh token gives one that is
    /// kept at once, where it was allowed to find libraries and to sync one in `mode`.
    async fn begin_for_library(&self, person: LibraryPerson, mode: Mode) -> Result<Beginning, ManagerError> {
        self.check_account_can_be_added()?;
        let path = match person {
            LibraryPerson::Anyone(registration) => return Ok(Beginning::Ask { registration, email: None }),
            LibraryPerson::Account(path) => path,
        };
        let beside = self.account(&path).ok_or_else(|| ManagerError::NoAccount(path.to_string()))?.account.clone();
        // Asked before the lock: Microsoft may take its time.
        let signed_in = beside.sign_in_for_library().await.map_err(ManagerError::Failed)?;
        let registration = beside.state().get().registration;
        if !finds_libraries(&signed_in, "", mode) {
            return Ok(Beginning::Ask { registration, email: signed_in.identity.email });
        }
        let _changing = self.changing.lock().await;
        self.end_sign_in(None).await;
        let number = crate::panic::lock(&self.sign_ins).next_number();
        self.keep_for_library(number, signed_in, registration, mode);
        tracing::info!("looking for a SharePoint library with the sign-in of {:?} (sign-in {number})", beside.id());
        Ok(Beginning::Ready(number))
    }

    /// Keeps the sign-in `number`, which finds libraries, for the one chosen. Called with
    /// `changing` held, and no sign-in under way.
    pub(super) fn keep_for_library(&self, number: u32, signed_in: SignedIn, registration: AppRegistration, mode: Mode) {
        let token = Arc::new(StaticToken::new(signed_in.tokens.access_token.clone()));
        let Some(client) = connect(CloudService::OneDrive, &self.options.endpoints, token, &self.http).sharepoint() else { return };
        let search = LibrarySearch { number, signed_in, since: Instant::now(), registration, mode, client };
        crate::panic::lock(&self.sign_ins).search = Some(Arc::new(search));
    }

    /// The sign-in `number` kept for a library, while its access token works.
    fn library_search(&self, number: u32) -> Result<Arc<LibrarySearch>, ManagerError> {
        let search = crate::panic::lock(&self.sign_ins).search.clone();
        search.filter(|search| search.number == number && search.expires_in() > 0).ok_or_else(|| ManagerError::Failed(NOT_KEPT.into()))
    }

    /// `Accounts.FollowedSites`: the SharePoint sites the person of the sign-in `number` follows.
    pub(crate) async fn followed_sites(&self, number: u32) -> Result<Found<Site>, ManagerError> {
        self.library_search(number)?.client.followed_sites().await.map_err(not_listed)
    }

    /// `Accounts.SearchSites`: the SharePoint sites `text` finds.
    pub(crate) async fn search_sites(&self, number: u32, text: &str) -> Result<Found<Site>, ManagerError> {
        self.library_search(number)?.client.search_sites(text).await.map_err(not_listed)
    }

    /// `Accounts.SiteLibraries`: the document libraries of the site with the id `site`.
    pub(crate) async fn site_libraries(&self, number: u32, site: &str) -> Result<Found<Library>, ManagerError> {
        self.library_search(number)?.client.site_libraries(site).await.map_err(not_listed)
    }

    /// `Accounts.AddLibrary`: the library that `address`, as the browser shows it, is in, added as an
    /// account signed in with the sign-in `number`, in the mode that one was for, with the folder
    /// `folder`, as `Folder.Register` takes one. One step for the caller: a library whose folder is
    /// refused is not added, and the refusal is the folder's own. The sign-in is over once the
    /// library is added; refused, it is kept for another choice.
    pub(crate) async fn add_library(&self, number: u32, address: &str, folder: &Path, connection: &Connection) -> Result<OwnedObjectPath, ManagerError> {
        // Asked before the lock: SharePoint may take its time.
        let Some((site, library)) = self.library_search(number)?.client.library_at(address).await.map_err(not_listed)? else {
            return Err(ManagerError::InvalidArgs(format!("{address:?} is in no SharePoint library this account reaches")));
        };
        let _changing = self.changing.lock().await;
        let search = self.library_search(number)?;
        // Taken out while the account is made, so that a cancel meanwhile says it came too late.
        crate::panic::lock(&self.sign_ins).search = None;
        let added = self.add_found(&search, site, library, folder, connection).await;
        if added.is_err() {
            // No sign-in began meanwhile: that takes `changing`.
            crate::panic::lock(&self.sign_ins).search = Some(search);
        }
        added
    }

    /// Makes `library` of `site` an account with the sign-in of `search`. Called with `changing` held.
    async fn add_found(&self, search: &LibrarySearch, site: Site, library: Library, folder: &Path, connection: &Connection) -> Result<OwnedObjectPath, ManagerError> {
        let service = CloudService::OneDrive;
        let mut signed_in = search.signed_in.clone();
        signed_in.tokens.expires_in = search.expires_in();
        let granted = signed_in.tokens.scope.as_deref().unwrap_or_default();
        let scope = access_scopes(service, true)
            .for_sign_in(search.mode == Mode::ReadWrite, granted)
            .ok_or_else(|| ManagerError::Failed(SignInFailure::LibrariesNotAllowed.said(DriveKind::SharePoint).to_string()))?;
        let new = NewAccountRegistration {
            library: Some(NewLibrary { drive: library.drive, config: LibraryConfig { name: library.name, site: site.name, web_url: library.web_url } }),
            ..NewAccountRegistration::onedrive(search.registration.clone())
        };
        let account = self.make_signed_in(connection, &signed_in, NewAccountAccess { scope, mode: search.mode }, &new, &[]).await.map_err(|refused| {
            ManagerError::Failed(match refused {
                Refused::AlreadyConnected { label, .. } => format!("this library is already added as '{label}'"),
                refused => refused.said(DriveKind::SharePoint).to_string(),
            })
        })?;
        if let Err(refused) = account.sync.folder_lifecycle().register_root(folder).await {
            if let Err(e) = self.remove_held(&account.path.as_ref(), connection).await {
                tracing::warn!("the library {} was added without a folder, and cannot be removed again: {e}", account.id);
            }
            return Err(refused.into());
        }
        tracing::info!("added a SharePoint library as the account {:?} ({})", account.account.state().get().label, account.id);
        Ok(account.path.clone())
    }
}
