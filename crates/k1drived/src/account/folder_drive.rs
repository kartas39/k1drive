//! The drive a folder shows, as the folder asks it ([`FolderDrive`]): whether it may be read and
//! changed now ([`DriveAvailability`]), its quota, and what the folder tells about it. A folder knows no
//! account: it is given the drive, and whoever is the drive answers from the account that reaches it.
//!
//! An account's own drive is the account itself, [`AccountService`], which answers from its state
//! ([`decide_own_drive_availability`]). An account has exactly one.

use tokio::sync::watch;

use super::all_files_consent::AllFilesConsent;
use super::library_rule::LibraryRuleRead;
use super::quota::Quota;
use super::state::{AccountSnapshot, SignInState, WritesRefusal};
use super::AccountService;
use crate::config::{DriveId, Mode};

/// What a folder asks of the drive it shows (`crate::account_folder`): the one thing the folder is
/// made with for all of it. The daemon's is the [`AccountService`].
pub trait FolderDrive: Send + Sync {
    /// Whether the drive may be read and changed, as it is now. Asked again each time it matters:
    /// a folder that holds its lock asks under it, as an answer from before may be old by then.
    fn availability(&self) -> DriveAvailability;
    /// Says when to ask [`availability`](Self::availability) again. A change made after this call is not missed.
    fn changes(&self) -> DriveAvailabilityWatch;
    /// The drive's one quota, which the uploads' space check reads and adjusts.
    fn quota(&self) -> Quota;
    /// The folder's cycle saw the account's token reach `drive`, which is not the drive
    /// the folder was listed from.
    fn drive_seen(&self, drive: &str);
    /// Whether the folder's cycle is to ask what a library's owner makes of a change
    /// (`CloudDrive::read_library_rule`): for a SharePoint library `config.toml` says is read-write.
    fn wants_library_rule(&self) -> bool;
    /// The folder's cycle asked, and `read` came.
    fn library_rule_read(&self, read: &LibraryRuleRead);
    /// The folder's plan counted `unsent` unsent changes. For an account whose user asked
    /// for read-only while changes were unsent: the count shown is this one
    /// (`AccountSnapshot::read_only_wish`, written here when it changed), and at
    /// 0 the account switches (`AccountService::switch_to_read_only_when_sent`, in a task
    /// of its own: this never waits). Nothing for an account that keeps no such wish.
    /// Called by the folder, from the report it gave its sync
    /// (`FolderStartInput::unsent_count_report`), after every published plan.
    fn tell_unsent_count(&self, unsent: u64);
    /// The span of the folder's own work (`k1drive_logging::account_span`), so that its lines name
    /// the account.
    fn span(&self) -> tracing::Span;
}

/// Whether a drive may be read and changed now, and why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveAvailability {
    /// Why the drive may not be read now; `None` when it may. The folder's sending is held then,
    /// and no folder is registered.
    pub read_refusal: Option<ReadRefusal>,
    /// The mode the folder follows: its mount takes changes or refuses them.
    pub mode: Mode,
    /// Why the drive may not be changed now; `None` when it may, and when it is read-only by the
    /// user's choice (that is the folder's own hold, `SendingHold::FolderReadOnly`).
    pub writes_refusal: Option<WritesRefusal>,
    /// The drive the account's token was last seen to reach: what a start falls back to when
    /// neither the folder's store nor `config.toml` names one. `None` before the first sign-in.
    pub live_drive: Option<DriveId>,
    /// Whether the account may reach files that are not its own: what the folder says of a shared
    /// folder that refuses its listing.
    pub all_files_consent: AllFilesConsent,
}

/// Why nothing of a drive may be read now. Of the drive as a whole: one request the cloud refused
/// is `cloud_steps::cloud_refusal`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadRefusal {
    SignedOut,
    SigningIn,
    /// The account's token is in a Secret Service that does not answer yet.
    WaitingForSecretService,
}

/// Says that a drive's availability may have changed, and nothing of what it is:
/// [`FolderDrive::availability`] is asked then.
pub struct DriveAvailabilityWatch(watch::Receiver<AccountSnapshot>);

impl DriveAvailabilityWatch {
    /// The availability follows `account`, the state of the account that reaches the drive: every
    /// change of it is told, also one that leaves the availability as it was. A hold a step of the sync
    /// set by itself ends at the next of them (`sync_tasks::stop_order::hold_for_sign_out`).
    pub(crate) fn new(account: watch::Receiver<AccountSnapshot>) -> Self {
        Self(account)
    }

    /// Returns when there was a change since this was made or last returned, which is taken as
    /// seen: true; false once the account is gone.
    pub(crate) async fn changed(&mut self) -> bool {
        self.0.changed().await.is_ok()
    }
}

/// What `account`'s state says of its own drive. Pure. Why it may not be changed is the account's
/// one decision (`AccountSnapshot::writes_refusal`, which `LastError` says too).
pub(crate) fn decide_own_drive_availability(account: &AccountSnapshot) -> DriveAvailability {
    DriveAvailability {
        read_refusal: match account.state {
            SignInState::SignedIn => None,
            SignInState::SignedOut => Some(ReadRefusal::SignedOut),
            SignInState::SigningIn => Some(ReadRefusal::SigningIn),
            SignInState::WaitingForSecretService => Some(ReadRefusal::WaitingForSecretService),
        },
        mode: account.mode,
        writes_refusal: account.writes_refusal.clone(),
        live_drive: DriveId::new(account.live_drive.clone()),
        all_files_consent: account.all_files_consent,
    }
}

/// The account's own drive.
impl FolderDrive for AccountService {
    fn availability(&self) -> DriveAvailability {
        decide_own_drive_availability(&self.state.get())
    }

    fn changes(&self) -> DriveAvailabilityWatch {
        DriveAvailabilityWatch::new(self.state.subscribe())
    }

    fn quota(&self) -> Quota {
        self.quota.clone()
    }

    fn drive_seen(&self, drive: &str) {
        AccountService::drive_seen(self, drive);
    }

    fn wants_library_rule(&self) -> bool {
        AccountService::wants_library_rule(self)
    }

    fn library_rule_read(&self, read: &LibraryRuleRead) {
        self.take_library_rule(read);
    }

    fn span(&self) -> tracing::Span {
        self.span.clone()
    }

    fn tell_unsent_count(&self, unsent: u64) {
        let shown = self.state.get().read_only_wish;
        if shown.is_none() && !self.config.account(&self.id).is_some_and(|account| account.read_only_wanted) {
            return;
        }
        // Written when it changed: every plan says the count, and most say the one before.
        if shown.is_some_and(|wish| wish.unsent != unsent) {
            self.state.update(|s| {
                if let Some(wish) = &mut s.read_only_wish {
                    wish.unsent = unsent;
                }
            });
        }
        if unsent == 0 {
            // In a task of its own: the plan's task, which calls this, never waits for the switch, which waits for it.
            if let (Some(service), Ok(runtime)) = (self.me.upgrade(), tokio::runtime::Handle::try_current()) {
                crate::task_start::task_on(&runtime, async move { service.switch_to_read_only_when_sent().await });
            }
        }
    }
}

#[cfg(test)]
mod tests;
