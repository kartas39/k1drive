//! Every sentence the daemon says to a person about what is wrong, in one place: each case
//! of trouble is a type of the layer that keeps it, and its sentence is here, as its
//! `Display`. Nothing else in the daemon writes such a sentence; a lower layer that logs a
//! case, or joins cases into `LastError`, says it through `Display`.
//!
//! A layer of its own, after `daemon` and before `dbus`: it sees every type of trouble,
//! and the bus takes its sentences from it.
//!
//! - `account_sentences` — an account's sign-in, its switch to read-write, and why it runs
//!   read-only;
//! - `config_sentences` — `config.toml` and the accounts in it;
//! - `status_sentences` — a folder's trouble, and what holds its uploads and downloads.
//!
//! A case whose sentence names the account's service — Microsoft or Google, OneDrive or Google
//! Drive (`docs/design/google-drive.md` §7.7) — is said for that service: [`ForService`], whose
//! [`said`](ForService::said) is the `Display`.

use std::fmt;

use crate::cloud_service::CloudService;

mod account_sentences;
mod config_sentences;
mod status_sentences;

pub use account_sentences::drive_not_known;

/// The drive an account of `service` has, as a sentence names it: "OneDrive drive" (a person's
/// OneDrive, or an organization's), "Google Drive" (My Drive).
pub(crate) fn drive_of(service: CloudService) -> &'static str {
    match service {
        CloudService::OneDrive => "OneDrive drive",
        CloudService::GoogleDrive => "Google Drive",
    }
}

/// A case of trouble whose sentence names the account's service.
pub trait ForService {
    /// Writes the sentence for an account of `service`.
    fn say(&self, f: &mut fmt::Formatter<'_>, service: CloudService) -> fmt::Result;

    /// The sentence for an account of `service`, as a `Display`.
    fn said(&self, service: CloudService) -> Said<'_, Self> {
        Said(self, service)
    }
}

/// A case's sentence for an account of a service ([`ForService::said`]).
pub struct Said<'a, T: ?Sized>(&'a T, CloudService);

impl<T: ForService + ?Sized> fmt::Display for Said<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.say(f, self.1)
    }
}
