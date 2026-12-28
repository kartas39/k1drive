//! `Accounts.SignIn` and `Accounts.SignInWithDeviceCode`: a sign-in for a new account, in the
//! browser or with a device code. It belongs to no account: the manager runs it, and until it
//! has succeeded and its drive is known not to be another account's, nothing exists for it —
//! no id, no entry in `config.toml`, no directory, no stored token, no object on the bus.
//! Then the account is made, already signed in. One at a time, whichever way; each has a
//! number, and ends once. A sign-in for a SharePoint library makes no account by itself: it is
//! kept for the library to be found and added with (`libraries`). One for the OneDrive of a person
//! whose library is here needs no browser where they allowed enough already
//! (`Accounts.SignInBeside`).

use std::sync::Arc;

use k1drive_dbus::account_path;
use k1drive_dbus::sign_in::{ALREADY_ADDED, CANCELLED, FAILED, READY, SIGNED_IN};
use k1drive_oauth::loopback::Answer;
use k1drive_oauth::oauth_client::OAuthClient;
use tokio::sync::oneshot;
use zbus::{ObjectPath, OwnedObjectPath};
use zbus::Connection;

use super::libraries::LibrarySearch;
use super::unowned_tokens::STORE_ANSWER;
use super::{follow_mode, remove_account_dir, Account, AccountManager, ManagerError};
use crate::account::account_trouble::SignInFailure;
use crate::account::attempt::{self, Attempt, BrowserAttempt, DeviceCodeAttempt, SignedIn, UserCode};
use crate::account::state::AccountSnapshot;
use crate::cloud_service::{access_scopes, CloudService, ForDrive};
use crate::account::{claim_new, new_account_access, own_registration, signed_in_sentence, NewAccountAccess, NewAccountRegistration, Refused};
use crate::account::secret::{Missing, SecretId};
use crate::config::{AccountId, AppRegistration, Mode};

/// The sign-ins `Accounts.SignIn` and `Accounts.SignInWithDeviceCode` answered: the number of
/// the last one, which is never given again while the daemon runs, and the one under way.
#[derive(Default)]
pub(super) struct SignIns {
    last: u32,
    under_way: Option<UnderWay>,
    /// The last sign-in, where it was for a SharePoint library that is not added yet: kept until
    /// it is, a cancel or the next sign-in. Never beside one under way.
    pub(super) search: Option<Arc<LibrarySearch>>,
}

impl SignIns {
    /// The number of the sign-in that begins.
    pub(super) fn next_number(&mut self) -> u32 {
        self.last = self.last.wrapping_add(1);
        self.last
    }
}

/// What a sign-in for a new account is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SignInPurpose {
    /// The drive of the person who signs in.
    OwnDrive,
    /// A SharePoint library they choose once they have.
    Library,
}

/// The sign-in that has not ended: whoever takes it out of [`SignIns`] ends it, and says
/// how.
struct UnderWay {
    number: u32,
    /// Ends its wait for the tokens.
    cancel: oneshot::Sender<()>,
    /// The connection its end is said on.
    connection: Connection,
}

/// What the browser reads once a sign-in for a SharePoint library went through.
const LIBRARY_NEXT: &str = "You are signed in. Go back to K1Drive to choose the library.";

/// How far [`AccountManager::make_signed_in`] got with an account before a step failed.
#[derive(Clone, Copy)]
enum Unfinished {
    /// The secret store refused its token, and it is not listed.
    TokenNotStored,
    /// Listed, with its token stored, and not put on the bus.
    NotOnBus,
}

/// How a sign-in ended: the outcome, the message and the account of `SignInFinished`.
struct End {
    outcome: &'static str,
    message: String,
    account: Option<OwnedObjectPath>,
}

impl End {
    fn failed(why: impl Into<String>) -> Self {
        Self { outcome: FAILED, message: why.into(), account: None }
    }
}

impl AccountManager {
    /// `Accounts.SignIn`: starts a sign-in in the browser for a new OneDrive account with
    /// `registration`, the app registration the account keeps, asking for the scope of `mode`,
    /// the mode chosen for it ([`new_account_access`]), with Microsoft's account picker: a new
    /// account is any account. Its number and the URL to open ([`start_sign_in`](Self::start_sign_in)).
    pub(crate) async fn sign_in(
        self: &Arc<Self>,
        connection: &Connection,
        registration: AppRegistration,
        mode: Mode,
    ) -> Result<(u32, String), ManagerError> {
        self.sign_in_in_browser(connection, NewAccountRegistration::onedrive(registration), mode).await
    }

    /// `Accounts.SignInToService`: [`sign_in`](Self::sign_in) for a new account of `service`,
    /// whose app registration is the person's own alone:
    /// its `client_id` and `client_secret`, kept with the account. Refused `InvalidArgs` for a
    /// service that is not one, a client ID the service does not take, or an empty secret.
    pub(crate) async fn sign_in_to_service(
        self: &Arc<Self>,
        connection: &Connection,
        service: &str,
        client_id: &str,
        client_secret: &str,
        mode: Mode,
    ) -> Result<(u32, String), ManagerError> {
        let new = own_registration(service, client_id, client_secret).map_err(ManagerError::InvalidArgs)?;
        self.sign_in_in_browser(connection, new, mode).await
    }

    /// A sign-in in the browser for a new account with `new`: the service's account picker.
    async fn sign_in_in_browser(self: &Arc<Self>, connection: &Connection, new: NewAccountRegistration, mode: Mode) -> Result<(u32, String), ManagerError> {
        let service = new.service;
        let start = async move |oauth| {
            let browser = BrowserAttempt::bind(oauth, service).await?;
            let url = browser.picker_url();
            Ok((Attempt::from(browser), url))
        };
        let access = new_account_access(service, mode);
        self.start_sign_in(connection, new, SignInPurpose::OwnDrive, access, start).await
    }

    /// `Accounts.SignInBeside`: a sign-in for the OneDrive of the person of `account`, which is
    /// their SharePoint library, with its app registration. Where what they allowed is enough to
    /// sync it in `mode`, the account's refresh token gives one, and there is no URL; else it is in
    /// the browser, as the person of `account`. Either way it ends as
    /// [`sign_in`](Self::sign_in)'s does.
    pub(crate) async fn sign_in_beside(self: &Arc<Self>, connection: &Connection, account: &ObjectPath<'_>, mode: Mode) -> Result<(u32, Option<String>), ManagerError> {
        self.check_account_can_be_added()?;
        let service = CloudService::OneDrive;
        let beside = self.account(account).ok_or_else(|| ManagerError::NoAccount(account.to_string()))?.account.clone();
        // Asked before anything is ended: Microsoft may take its time, or refuse.
        let tokens = beside.tokens_for_another().await.map_err(ManagerError::Failed)?;
        let AccountSnapshot { registration, email, .. } = beside.state().get();
        let new = NewAccountRegistration::onedrive(registration);
        let (scopes, writes) = (access_scopes(service, false), mode == Mode::ReadWrite);
        let granted = tokens.scope.as_deref().unwrap_or_default();
        let enough = scopes.for_sign_in(writes, granted).filter(|_| !writes || (scopes.grants_writes)(granted));
        let Some(scope) = enough else {
            let start = async move |oauth| {
                let browser = BrowserAttempt::bind(oauth, service).await?;
                let url = if email.is_empty() { browser.picker_url() } else { browser.pinned_url(&email) };
                Ok((Attempt::from(browser), Some(url)))
            };
            return self.start_sign_in(connection, new, SignInPurpose::OwnDrive, new_account_access(service, mode), start).await;
        };
        let start = async move |oauth| Ok((Attempt::Given { oauth, tokens }, None));
        self.start_sign_in(connection, new, SignInPurpose::OwnDrive, NewAccountAccess { scope, mode }, start).await
    }

    /// `Accounts.SignInWithDeviceCode`: [`sign_in`](Self::sign_in) with a device code. Its
    /// number, and the code, where to enter it and how long it works.
    pub(crate) async fn sign_in_with_device_code(
        self: &Arc<Self>,
        connection: &Connection,
        registration: AppRegistration,
        mode: Mode,
    ) -> Result<(u32, UserCode), ManagerError> {
        let start = async |oauth| {
            let attempt = DeviceCodeAttempt::request(oauth).await?;
            let code = attempt.user_code();
            Ok((Attempt::from(attempt), code))
        };
        let access = new_account_access(CloudService::OneDrive, mode);
        self.start_sign_in(connection, NewAccountRegistration::onedrive(registration), SignInPurpose::OwnDrive, access, start).await
    }

    /// A sign-in for a new account with `new`, for `purpose`, asking for the scope of `access`, which
    /// `start` starts: its number, and what `start` gave to tell the user. Refused, with
    /// nothing started, while the start waits for the Secret Service, when `config.toml`
    /// cannot be read or `start` cannot start it (the listener cannot be bound, Microsoft
    /// gives no device code). One under way is ended as `cancelled` only once nothing can
    /// refuse the new one any more: a refused call ends nothing. The attempt is started
    /// before `changing` is taken: a device code is asked of Microsoft, which no change of
    /// the accounts waits for.
    ///
    /// The sign-in ends once: when its attempt ends ([`finish_sign_in`](Self::finish_sign_in)),
    /// at a [`cancel_sign_in`](Self::cancel_sign_in), or at the next sign-in.
    pub(super) async fn start_sign_in<A>(
        self: &Arc<Self>,
        connection: &Connection,
        new: NewAccountRegistration,
        purpose: SignInPurpose,
        access: NewAccountAccess,
        start: impl AsyncFnOnce(OAuthClient) -> Result<(Attempt, A), SignInFailure>,
    ) -> Result<(u32, A), ManagerError> {
        self.check_account_can_be_added()?;
        let (endpoints, http) = (self.options.endpoints.clone(), self.http.clone());
        let mut oauth = attempt::oauth_client(self.http.clone(), new.service, &self.options.endpoints, &new.registration, access.scope);
        if let Some(secret) = &new.client_secret {
            oauth = oauth.with_client_secret(secret.clone());
        }
        let (attempt, told) = start(oauth).await.map_err(|failure| ManagerError::Failed(failure.said(new.drive_kind()).to_string()))?;
        let _changing = self.changing.lock().await;
        // Nothing refuses this one from here on: the one under way gives way to it.
        self.end_sign_in(None).await;
        let (cancel, cancelled) = oneshot::channel();
        let number = {
            let mut sign_ins = crate::panic::lock(&self.sign_ins);
            let number = sign_ins.next_number();
            sign_ins.under_way = Some(UnderWay { number, cancel, connection: connection.clone() });
            number
        };
        // Weak: the task waits for the tokens, and holds nothing of the daemon meanwhile.
        let (manager, timeout) = (Arc::downgrade(self), self.options.sign_in_timeout);
        let service = new.service;
        crate::task_start::task(async move {
            // The browser's request stays unanswered until the account is made or refused.
            let (signed_in, browser) = match attempt.tokens(timeout, cancelled).await {
                Ok((tokens, browser)) => (attempt::confirm(tokens, new.service, purpose == SignInPurpose::Library, &endpoints, &http).await, browser),
                Err(why) => (Err(why), None),
            };
            let Some(manager) = manager.upgrade() else { return };
            manager.finish_sign_in(number, purpose, access, &new, signed_in, browser).await;
        });
        tracing::info!("signing a new {} account in, {} (sign-in {number})", service.as_str(), access.mode.as_str());
        Ok((number, told))
    }

    /// Refuses a sign-in for a new account that could not be added at its end.
    pub(super) fn check_account_can_be_added(&self) -> Result<(), ManagerError> {
        // The account could not be written: said before the sign-in is started.
        self.config.check_writable().map_err(|e| ManagerError::Failed(e.to_string()))?;
        // Nor could its token be stored, while the store is not there. One with no default
        // collection makes it when the token is stored, with its own prompt.
        if *self.secret_store_awaited.borrow() == Some(Missing::Store) {
            return Err(ManagerError::Failed(crate::account::WAITING_FOR_SECRET_SERVICE.into()));
        }
        Ok(())
    }

    /// `Accounts.CancelSignIn`: ends the sign-in `number` as `cancelled`, and says whether
    /// it did. One kept for a library to be added is forgotten: how it ended was said already.
    /// `false` for a number that is not under way — ended already, or being made
    /// an account: then nothing changes, and for the second `signed-in` or `failed`
    /// follows. It waits for nothing: not for a change of the accounts, nor for the secret store.
    pub(crate) async fn cancel_sign_in(&self, number: u32) -> bool {
        self.end_sign_in(Some(number)).await
    }

    /// Takes the sign-in under way, `only` the one with that number: whoever gets it ends
    /// it, so it ends once.
    fn take_sign_in(&self, only: Option<u32>) -> Option<UnderWay> {
        let mut sign_ins = crate::panic::lock(&self.sign_ins);
        match &sign_ins.under_way {
            Some(under_way) if only.is_none_or(|number| under_way.number == number) => sign_ins.under_way.take(),
            _ => None,
        }
    }

    /// Ends the sign-in under way, `only` the one with that number, as `cancelled`: its
    /// wait for the tokens ends, and whatever the browser still answers is dropped. One kept for
    /// a library is forgotten, with nothing said. Whether there was one to end.
    pub(super) async fn end_sign_in(&self, only: Option<u32>) -> bool {
        let search = {
            let mut sign_ins = crate::panic::lock(&self.sign_ins);
            sign_ins.search.take_if(|search| only.is_none_or(|number| search.number == number))
        };
        let Some(UnderWay { number, cancel, connection }) = self.take_sign_in(only) else { return search.is_some() };
        let _ = cancel.send(());
        tracing::info!("the sign-in {number} of a new account is cancelled");
        self.say_finished(&connection, number, End { outcome: CANCELLED, message: String::new(), account: None }).await;
        true
    }

    /// The attempt of the sign-in `number`, which asked for `access`, ended: `signed_in`, or
    /// why there is none. Nothing follows when the sign-in was ended meanwhile. Otherwise it is
    /// under way no longer, the account is made ([`make_signed_in`](Self::make_signed_in))
    /// with `changing` held, and the outcome said: to `browser`, a sign-in in the browser's,
    /// when its request still waits for an answer, and then on the bus. A sign-in that was
    /// ended meanwhile leaves the browser untold.
    ///
    /// The other accounts' drives are settled first, before `changing` is taken: that asks
    /// the cloud, and no other change of the accounts waits for it. What it finds may be old
    /// by the time the account is made; the guard is asked again in the write itself,
    /// which sees every drive recorded since.
    ///
    /// A sign-in for a library that was allowed to find one makes no account: it is kept
    /// ([`LibrarySearch`]), and its outcome is `ready`.
    async fn finish_sign_in(
        &self,
        number: u32,
        purpose: SignInPurpose,
        access: NewAccountAccess,
        new: &NewAccountRegistration,
        signed_in: Result<SignedIn, SignInFailure>,
        browser: Option<Answer>,
    ) {
        let unsettled = match (&signed_in, purpose) {
            (Ok(_), SignInPurpose::OwnDrive) => self.siblings.settle().await,
            _ => Vec::new(),
        };
        let _changing = self.changing.lock().await;
        let Some(UnderWay { connection, .. }) = self.take_sign_in(Some(number)) else { return };
        // With each end, the sentence the browser reads.
        let signed_in = match purpose {
            SignInPurpose::OwnDrive => signed_in,
            SignInPurpose::Library => super::libraries::check_library_sign_in(signed_in, access.scope, access.mode),
        };
        let (end, sentence) = match signed_in {
            // Not reached: a wait that was cancelled is under way no longer.
            Err(SignInFailure::Cancelled) => (End { outcome: CANCELLED, message: String::new(), account: None }, String::new()),
            Err(why) => {
                let sentence = why.said(new.drive_kind()).to_string();
                (End::failed(sentence.clone()), sentence)
            }
            Ok(mut signed_in) if purpose == SignInPurpose::Library => {
                signed_in.tokens.scope = Some(signed_in.tokens.granted(access.scope));
                let email = signed_in.identity.email.clone().unwrap_or_default();
                self.keep_for_library(number, signed_in, new.registration.clone(), access.mode);
                (End { outcome: READY, message: email, account: None }, LIBRARY_NEXT.to_owned())
            }
            Ok(signed_in) => match self.make_signed_in(&connection, &signed_in, access, new, &unsettled).await {
                Ok(account) => {
                    let label = account.account.state().get().label;
                    tracing::info!("added the account {label:?} ({})", account.id);
                    let sentence = signed_in_sentence(signed_in.identity.email.as_deref());
                    (End { outcome: SIGNED_IN, message: label, account: Some(account.path.clone()) }, sentence)
                }
                Err(refused) => {
                    let sentence = refused.said(new.drive_kind()).to_string();
                    let end = match refused {
                        Refused::AlreadyConnected { id, label } => End { outcome: ALREADY_ADDED, message: label, account: account_path(&id) },
                        _ => End::failed(sentence.clone()),
                    };
                    (end, sentence)
                }
            },
        };
        if let Some(browser) = browser.filter(|_| !sentence.is_empty()) {
            browser.say(&sentence);
        }
        if end.outcome != SIGNED_IN && end.outcome != READY {
            tracing::info!("the sign-in {number} of a new account ended: {} {}", end.outcome, end.message);
        }
        self.say_finished(&connection, number, end).await;
    }

    /// The account of a sign-in that succeeded, made already signed in. Called with
    /// `changing` held.
    ///
    /// 1. The identity guard, as an account's own sign-in asks it, with `unsettled`, the
    ///    other accounts whose drive could not be learnt: in one write of `config.toml`,
    ///    the check, and the entry it allows, with its label, drive, person, `login_hint`, service,
    ///    app registration and the mode of `access`.
    ///    Refused, nothing was made.
    /// 2. The account built, its app registration's secret stored where its service has one,
    ///    then its token, and its session signed in. The secret store is asked with
    ///    `changing` held (limitations log A31).
    /// 3. Listed, and put on the bus.
    ///
    /// A step that fails takes back what the steps before it made. The entry is written
    /// before the token is stored, so that a daemon that stops in between leaves a
    /// signed-out account anybody can see, sign in again or remove — never a token in the
    /// secret store that no account owns.
    pub(super) async fn make_signed_in(
        &self,
        connection: &Connection,
        signed_in: &SignedIn,
        access: NewAccountAccess,
        new: &NewAccountRegistration,
        unsettled: &[AccountId],
    ) -> Result<Arc<Account>, Refused> {
        let entry = self.config.update(|config| claim_new(config, &signed_in.identity, new, access.mode, unsettled))?;
        let account = match self.build(&entry) {
            Ok(account) => account,
            Err(e) => {
                // What was made before it failed: the entry, the directory, and its place
                // among the accounts the identity guard looks at.
                if let Err(e) = self.config.remove_account(&entry.id) {
                    tracing::warn!("cannot take the account {:?} out of config.toml again: {e}", entry.label);
                }
                if let Some(paths) = self.paths.account(&entry.id) {
                    remove_account_dir(&paths.dir);
                }
                self.siblings.remove(&entry.id);
                return Err(Refused::NotMade { detail: e.to_string() });
            }
        };
        if let Some(secret) = &new.client_secret {
            if let Err(e) = account.account.keep_client_secret(secret).await {
                self.unmake(&account, connection, Unfinished::TokenNotStored).await;
                return Err(e);
            }
        }
        if let Err(e) = account.account.start_signed_in(signed_in, access.scope).await {
            self.unmake(&account, connection, Unfinished::TokenNotStored).await;
            return Err(e);
        }
        follow_mode(&account).await;
        // Listed before it is on the bus, as an account `add` makes is.
        self.list(Arc::clone(&account));
        if let Err(e) = self.export(connection, &account).await {
            self.unmake(&account, connection, Unfinished::NotOnBus).await;
            return Err(Refused::NotOnBus { detail: e.to_string() });
        }
        // The name and the quota come after the account does, and so do its neighbours that were
        // signed out.
        let service = Arc::clone(&account.account);
        crate::task_start::task(async move {
            service.refresh_account_info().await;
            service.share_sign_in();
        });
        Ok(account)
    }

    /// Leaves nothing of an account [`make_signed_in`](Self::make_signed_in) could not
    /// finish, as `Accounts.Remove` leaves nothing of an account with no folder: no object
    /// on the bus, no stored token, no entry in `config.toml`, no directory. `unfinished`
    /// says how far the making got.
    ///
    /// A stored token the secret store does not let go of stays, and so does the account's
    /// directory: it is the record by which the next start finds the token and deletes it,
    /// and the directory after it (`AccountManager::remove_unowned_tokens`).
    async fn unmake(&self, account: &Account, connection: &Connection, unfinished: Unfinished) {
        self.unexport(connection, account, true).await;
        let token_left = match unfinished {
            // No delete, which could only show the unlock prompt that refused the token once
            // more. A store that failed may still have stored it, its reply lost: the secret store
            // is asked, with no unlock, and only one that says it has the token keeps the
            // directory. One that cannot say failed the store the same way.
            Unfinished::TokenNotStored => {
                let store = self.secret_store();
                let mut stored = false;
                for slot in SecretId::of_account(&account.id) {
                    stored |= matches!(tokio::time::timeout(STORE_ANSWER, store.exists(&slot)).await, Ok(Ok(true)));
                }
                if stored {
                    tracing::warn!(
                        "the secret store kept the refresh token of the account {}, which could not be added, though it refused \
                         it; it is deleted at the next start that finds the secret store open",
                        account.id
                    );
                }
                stored
            }
            Unfinished::NotOnBus => {
                self.unlist(account);
                match account.account.retire().await {
                    Ok(()) => false,
                    Err(e) => {
                        tracing::warn!(
                            "cannot delete the refresh token of the account {}, which could not be added: {e}; it is deleted at \
                             the next start that finds the secret store open",
                            account.id
                        );
                        true
                    }
                }
            }
        };
        if let Err(e) = self.config.remove_account(&account.id) {
            tracing::warn!("cannot take the account {} out of config.toml again: {e}", account.id);
        }
        if !token_left {
            remove_account_dir(&account.paths.dir);
        }
        self.siblings.remove(&account.id);
    }

    /// `Accounts.SignInFinished` for the sign-in `number`, after the change of
    /// `Accounts.List` when it made an account.
    async fn say_finished(&self, connection: &Connection, number: u32, end: End) {
        let none = ObjectPath::from_static_str_unchecked("/");
        let account = end.account.as_ref().map_or(none, |path| path.as_ref());
        let listed = end.outcome == SIGNED_IN;
        if let Err(e) = self.options.bus.sign_in_finished(connection, number, end.outcome, &end.message, &account, listed).await {
            tracing::warn!("cannot say how the sign-in {number} ended: {e}");
        }
    }
}
