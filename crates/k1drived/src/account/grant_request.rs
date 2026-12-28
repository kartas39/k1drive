//! The sign-ins that widen a signed-in account's grant: the switch to read-write
//! (`GrantRequest::Writes`, begun by `mode`'s `set_mode`), the consent to reach all files
//! (`GrantRequest::AllFiles`) and the one to find the organization's libraries
//! (`GrantRequest::Libraries`), which asks for all files too. Each is a sign-in pinned to the account, taken only for the
//! account's own drive, that changes nothing but `LastError` when it does not go through; the
//! account syncs on with the token it has meanwhile. A consent is the switch's sign-in with
//! another scope and another commit, so they are one.
//!
//! **State owned:** none of its own: the attempt's generation and cancel are the account's
//! `session`'s, shared with every sign-in of the account.
//!
//! **Tested without the rest:** the read-write switch's tests (`mode`'s), and the consents'
//! over a fake Microsoft (`tests/all_files_consent.rs`); the drive a grant is taken for, pure:
// test: a_grant_is_taken_only_for_the_accounts_own_recorded_drive

use super::*;

/// What a sign-in pinned to a signed-in account asks to be granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantRequest {
    /// The consent to change files: the switch to read-write.
    Writes,
    /// The consent to reach every file the person can open: folders shared with them and their
    /// organization's libraries.
    AllFiles,
    /// The consent to find their organization's libraries, and to reach every file with it.
    Libraries,
}

impl GrantRequest {
    /// The scope the request asks for, of an account of `scopes` whose mode `read_write` says;
    /// `None` for the consent of a service that has none.
    fn scope(self, scopes: &k1drive_oauth::access_scopes::AccessScopes, read_write: bool) -> Option<&'static str> {
        match self {
            Self::Writes => Some(scopes.read_write),
            Self::AllFiles | Self::Libraries => self.consent_scopes(scopes).map(|consent| consent.for_mode(read_write)),
        }
    }

    /// The scopes of the consent the request asks; `None` for the switch to read-write, and for a
    /// consent the service has not.
    fn consent_scopes(self, scopes: &k1drive_oauth::access_scopes::AccessScopes) -> Option<&k1drive_oauth::access_scopes::ConsentScopes> {
        match self {
            Self::Writes => None,
            Self::AllFiles => scopes.all_files.as_ref(),
            Self::Libraries => scopes.libraries.as_ref(),
        }
    }

    /// What the request is refused with for an account that is not signed in.
    pub(super) fn not_signed_in(self) -> ModeError {
        ModeError::NotSignedIn(
            match self {
                Self::Writes => "sign in first; then switch the account to read-write",
                Self::AllFiles => "sign in first; then allow access to all files",
                Self::Libraries => "sign in first; then allow access to the SharePoint libraries",
            }
            .into(),
        )
    }

    /// Whether a token response to the request, which asked for `asked`, `granted` what it
    /// asked.
    fn is_granted(self, scopes: &k1drive_oauth::access_scopes::AccessScopes, asked: &str, granted: &str) -> bool {
        match self {
            Self::Writes => (scopes.grants_writes)(granted),
            Self::AllFiles | Self::Libraries => self.consent_scopes(scopes).is_some_and(|consent| (consent.is_granted)(granted, asked == consent.read_write)),
        }
    }
}

impl AccountService {
    /// `Account.BeginAllFilesConsent`: begins the sign-in that asks for the consent to reach all
    /// files, and answers its URL; empty when none is needed: the account's consent is given
    /// already, or its service or kind needs none. Refused `NotSignedIn` unless the account is
    /// signed in, and `Failed` while its kind is not known: a consent then could not be told given.
    /// Nothing changes until the sign-in grants it for the account's own drive; then the grant is
    /// recorded, and every refresh asks for it.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn begin_all_files_consent(self: &Arc<Self>) -> Result<String, ModeError> {
        let started = self.ask_consent(GrantRequest::AllFiles, async |oauth| self.start_in_browser(oauth).await).await?;
        Ok(started.unwrap_or_default())
    }

    /// [`begin_all_files_consent`](Self::begin_all_files_consent) with a device code: the code,
    /// where to enter it and how long it works; `None` when none is needed.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn begin_all_files_consent_with_device_code(self: &Arc<Self>) -> Result<Option<UserCode>, ModeError> {
        self.offers_device_code().map_err(ModeError::Failed)?;
        self.ask_consent(GrantRequest::AllFiles, async |oauth| Self::start_with_device_code(oauth).await).await
    }

    /// `Account.BeginLibrariesConsent`: begins the sign-in that asks for the consent to find the
    /// organization's libraries, and to reach all files with it, given already or not: one page.
    /// Answers its URL; empty when it is given already. Refused as
    /// [`begin_all_files_consent`](Self::begin_all_files_consent), and `Failed` for an account
    /// that has no libraries. Not granted, it takes nothing away: the consent to reach all files
    /// stands as it did.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn begin_libraries_consent(self: &Arc<Self>) -> Result<String, ModeError> {
        let started = self.ask_consent(GrantRequest::Libraries, async |oauth| self.start_in_browser(oauth).await).await?;
        Ok(started.unwrap_or_default())
    }

    /// [`begin_libraries_consent`](Self::begin_libraries_consent) with a device code, as
    /// [`begin_all_files_consent_with_device_code`](Self::begin_all_files_consent_with_device_code).
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn begin_libraries_consent_with_device_code(self: &Arc<Self>) -> Result<Option<UserCode>, ModeError> {
        self.offers_device_code().map_err(ModeError::Failed)?;
        self.ask_consent(GrantRequest::Libraries, async |oauth| Self::start_with_device_code(oauth).await).await
    }

    /// The sign-in of the consent `request`, which `start` starts, where one is needed.
    async fn ask_consent<A>(
        self: &Arc<Self>,
        request: GrantRequest,
        start: impl AsyncFnOnce(OAuthClient) -> Result<(Attempt, A), SignInFailure>,
    ) -> Result<Option<A>, ModeError> {
        if self.is_retired() {
            return Err(ModeError::Failed(RETIRED.into()));
        }
        self.refuse_while_waiting().map_err(ModeError::Failed)?;
        let snapshot = self.state.get();
        if snapshot.state != SignInState::SignedIn {
            return Err(request.not_signed_in());
        }
        if !is_consent_to_ask(request, &snapshot)? {
            return Ok(None);
        }
        self.begin_grant_request(request, snapshot, start).await.map(Some)
    }

    /// Begins the sign-in of `request` for the account as `snapshot` read it, signed in: the
    /// drive recorded first where none is (the grant is taken only for it), the sign-in pinned
    /// to the account and started by `start` under `session`, a sign-in still waiting given up,
    /// `LastError` cleared; its tokens are awaited in a task of their own. What `start` gave to
    /// tell the user.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(super) async fn begin_grant_request<A>(
        self: &Arc<Self>,
        request: GrantRequest,
        snapshot: AccountSnapshot,
        start: impl AsyncFnOnce(OAuthClient) -> Result<(Attempt, A), SignInFailure>,
    ) -> Result<A, ModeError> {
        let Some(scope) = request.scope(self.scopes(), snapshot.mode == Mode::ReadWrite) else {
            return Err(ModeError::Failed(format!("{} asks for no such consent", self.service.name())));
        };
        // The sign-in is taken only for the account's recorded drive: with none recorded it
        // could only fail, after the trip through the browser. So the drive is asked for now,
        // and the request refused before any URL when it cannot be recorded.
        if self.config.account(&self.id).is_some_and(|mine| mine.drive_id.is_none()) {
            if let Err(e) = self.learn_drive().await {
                return Err(ModeError::Failed(format!("{} ({e})", super::drive_not_known(self.service))));
            }
        }
        // Read before the lock: the secret store may prompt the user to unlock it.
        let client_secret = self.kept_client_secret().await.map_err(ModeError::Failed)?;
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let (attempt, told, generation) = {
            let mut session = self.session.lock().await;
            // Asked again under the lock: a sign-out and a new sign-in in the
            // meantime must not have their attempt cancelled by this request.
            if self.state.get().state != SignInState::SignedIn {
                return Err(request.not_signed_in());
            }
            // A change of the app registration that went through meanwhile: this sign-in, of
            // the registration before, cannot be taken.
            if self.state.get().registration != snapshot.registration {
                return Err(ModeError::Failed(registration_changed_sentence(request).into()));
            }
            // In the browser, pinned to this account (`authorize_url`): the password asked for
            // again, its email filled in, so that a browser signed in to another account cannot
            // consent for it. A device code cannot be pinned; another account's drive is
            // refused all the same once the tokens come (`grant_refusal`). Started under
            // the lock, as `begin` starts a sign-in: a switch to read-only or a cancel that
            // comes while Microsoft is asked for a device code waits for the start, and then
            // ends what it started.
            let (attempt, told) = start(self.oauth_client(&snapshot.registration, scope, client_secret))
                .await
                .map_err(|failure| ModeError::Failed(failure.said(self.service).to_string()))?;
            // A sign-in still waiting for its tokens gives way to this one.
            session.generation += 1;
            if let Some(previous) = session.cancel.replace(cancel_tx) {
                let _ = previous.send(());
            }
            self.state.update(|s| {
                s.clear_error();
                s.waiting_sign_in = Some(session.generation);
            });
            (attempt, told, session.generation)
        };
        let attempt = SignInAttempt { attempt, cancel: cancel_rx, generation };
        let this = Arc::clone(self);
        crate::task_start::task(async move { this.finish_grant_request(request, attempt).await });
        Ok(told)
    }

    /// The tokens of `request`'s sign-in, and what they lead to.
    async fn finish_grant_request(&self, request: GrantRequest, attempt: SignInAttempt) {
        let (generation, asked) = (attempt.generation, attempt.attempt.scope());
        match self.complete_sign_in(attempt).await {
            Ok((tokens, browser)) => self.commit_grant_request(request, generation, asked, tokens, browser).await,
            Err(failure) => self.abort_grant_request(request, generation, GrantFailure::Failed(failure), None).await,
        }
        self.end_sign_in_wait(generation);
    }

    /// `request`, once its token response is in: only a grant of what it asked
    /// (`GrantRequest::is_granted`), for this account's own drive (asked with the new token), is
    /// taken. Then the refresh token is stored, the new token cached and what it was granted
    /// recorded, and only then, for the switch to read-write, `mode = "read-write"` written; the
    /// mode and the consent are worked out again. The consent writes nothing to `config.toml`:
    /// the grant is its one record. Anything else changes nothing but `LastError`. `browser`, a
    /// sign-in in the browser's, is told which it was; a request that is dropped says nothing.
    async fn commit_grant_request(&self, request: GrantRequest, generation: u64, asked: &'static str, tokens: TokenResponse, browser: Option<Answer>) {
        let granted = tokens.granted(asked);
        if !request.is_granted(self.scopes(), asked, &granted) {
            return self.abort_grant_request(request, generation, GrantFailure::NotGranted { granted }, browser).await;
        }
        let SignedIn { tokens, refresh_token, identity } = match attempt::confirm(tokens, self.service, self.library.is_some(), &self.endpoints, &self.http).await {
            Ok(signed_in) => signed_in,
            Err(failure) => {
                let failure = match failure {
                    SignInFailure::NoRefreshToken => GrantFailure::NoRefreshToken,
                    SignInFailure::Unidentified { detail } => GrantFailure::Unidentified { detail },
                    other => GrantFailure::Failed(other),
                };
                return self.abort_grant_request(request, generation, failure, browser).await;
            }
        };
        let session = self.session.lock().await;
        if session.generation != generation || self.is_retired() || self.state.get().state != SignInState::SignedIn {
            return;
        }
        let who = self.who();
        let refusal = match &self.config.current() {
            Some(config) => grant_refusal(config, &self.id, &identity, &who),
            None => Some(GrantFailure::ConfigUnreadable),
        };
        if let Some(why) = refusal {
            drop(session);
            return self.abort_grant_request(request, generation, why, browser).await;
        }
        // The token first: one that can write, for this very drive, is harmless under a
        // read-only mode (every refresh asks for Files.Read then), and the mode is written
        // only once it is stored.
        if let Err(e) = self.secrets.store(&refresh_token).await {
            drop(session);
            return self.abort_grant_request(request, generation, GrantFailure::NotStored { detail: e.to_string() }, browser).await;
        }
        // All with the token manager's refresh lock held: no refresh can run between recording the
        // grant and caching the new token, so none can record its narrower grant over it. The
        // grant and the drive are recorded before config.toml says read-write, so
        // a crash in between finds them; the new token is cached only once it does, and the
        // mode is worked out again under the same hold.
        let email = identity.email.clone().unwrap_or_default();
        let written = self
            .tokens
            .commit_as(&tokens, asked, || {
                let facts = self.read_grant(asked, &granted).with_identity(&identity);
                self.save_token_facts(&facts);
                // The check again, and the write it allows, in one step.
                let written = self.config.update(|config| match grant_refusal(config, &self.id, &identity, &who) {
                    Some(why) => Err(why),
                    None if request == GrantRequest::Writes => {
                        let mine = config.account_mut(&self.id).expect("checked above");
                        mine.mode = Mode::ReadWrite;
                        if !email.is_empty() {
                            mine.login_hint = email.clone();
                        }
                        Ok(())
                    }
                    None => Ok(()),
                });
                self.update_with_mode(|s| {
                    facts.apply(s);
                    if written.is_ok() {
                        s.clear_error();
                    }
                });
                written
            })
            .await;
        if let Err(why) = written {
            drop(session);
            return self.abort_grant_request(request, generation, why, browser).await;
        }
        if let Some(browser) = browser {
            browser.say(&granted_sentence(request, &who, self.service));
        }
        match request {
            GrantRequest::Writes => tracing::info!("the account {:?} is read-write now", self.id),
            GrantRequest::AllFiles => tracing::info!("the account {:?} reaches all files now", self.id),
            GrantRequest::Libraries => tracing::info!("the account {:?} finds its organization's libraries now", self.id),
        }
        drop(session);
        self.share_sign_in();
    }

    /// `request`'s sign-in that did not go through: `LastError` says why, and nothing
    /// else changes — the account stays signed in, as it was. Only for the current attempt;
    /// a cancel says nothing. `browser`, when it still waits for its answer, is told the
    /// same.
    async fn abort_grant_request(&self, request: GrantRequest, generation: u64, failure: GrantFailure, browser: Option<Answer>) {
        let session = self.session.lock().await;
        if session.generation != generation || failure == GrantFailure::Failed(SignInFailure::Cancelled) {
            return;
        }
        let trouble = AccountTrouble::Grant { request, failure };
        if let Some(browser) = browser {
            browser.say(&trouble.said(self.service).to_string());
        }
        self.state.update(|s| s.set_error(trouble));
    }
}

/// Whether the consent `request` has to be asked of an account as `snapshot` says it, or is given
/// or not needed; refused where it cannot be.
fn is_consent_to_ask(request: GrantRequest, snapshot: &AccountSnapshot) -> Result<bool, ModeError> {
    use all_files_consent::AllFilesConsent;
    use libraries_consent::LibrariesConsent;
    let kind_not_known = || Err(ModeError::Failed(KIND_NOT_KNOWN.into()));
    match request {
        GrantRequest::Writes => Ok(true),
        GrantRequest::AllFiles => match snapshot.all_files_consent {
            AllFilesConsent::NotNeeded | AllFilesConsent::Given => Ok(false),
            AllFilesConsent::NotKnown => kind_not_known(),
            AllFilesConsent::NotGiven => Ok(true),
        },
        GrantRequest::Libraries => match snapshot.libraries_consent {
            LibrariesConsent::Unavailable => Err(ModeError::Failed(sharepoint_sites::NO_LIBRARIES_HERE.into())),
            LibrariesConsent::Given => Ok(false),
            LibrariesConsent::NotKnown => kind_not_known(),
            LibrariesConsent::NotGiven => Ok(true),
        },
    }
}

/// What a consent is refused with while the account's kind was not read: it is read with the
/// account's info, at every start and sign-in.
const KIND_NOT_KNOWN: &str =
    "it is not known yet whether this is a work or school account, the only kind that needs it; try again once the account's info is read";

/// What a request is refused with when the account's app registration changed while it was
/// being started: its sign-in was made for the registration before.
fn registration_changed_sentence(request: GrantRequest) -> &'static str {
    match request {
        GrantRequest::Writes => "the account's app registration changed meanwhile; switch it to read-write again",
        GrantRequest::AllFiles => "the account's app registration changed meanwhile; allow access to all files again",
        GrantRequest::Libraries => "the account's app registration changed meanwhile; allow access to the SharePoint libraries again",
    }
}

/// What the browser says once a request of the account `who` of `service` went through.
fn granted_sentence(request: GrantRequest, who: &str, service: CloudService) -> String {
    match request {
        GrantRequest::Writes => format!("{who} can change files in {} now.", service.name()),
        GrantRequest::AllFiles => format!("K1Drive can reach files shared with {who} and the organization's libraries now."),
        GrantRequest::Libraries => format!("K1Drive can find the SharePoint libraries of {who}'s organization now."),
    }
}

/// Why a request whose sign-in is of `identity` is refused, if it is: it must be of the account
/// ([`sign_in::decide_sign_in_of`]): a sign-in as someone else changes nothing. Nothing else is asked of it. An
/// account with no drive recorded (a request records one before its sign-in begins, so only a
/// `config.toml` that lost it since) has none to compare with, and is told that.
pub(crate) fn grant_refusal(config: &Config, id: &AccountId, identity: &attempt::Identity, who: &str) -> Option<GrantFailure> {
    let Some(mine) = config.account(id) else { return Some(GrantFailure::Removed) };
    match sign_in::decide_sign_in_of(mine, identity) {
        SignInOf::NotKnown => Some(GrantFailure::DriveNotKnown),
        SignInOf::AnotherOne => Some(GrantFailure::OtherAccount { who: who.to_owned() }),
        SignInOf::TheAccount => None,
    }
}

#[cfg(test)]
mod tests;
