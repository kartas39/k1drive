//! Adding an account while its sign-in waits in the browser: [`SignInWait`], from
//! `Accounts.SignIn` (`SignInToService` for a service whose app registration has a secret) to the
//! `SignInFinished` of its number, and how it ended ([`SignInEnd`]); and one that added nothing
//! ([`FailedSignIn`]), with what it asked, to ask it again. What any sign-in the window asked
//! for is, while it waits in the browser: [`BrowserSignIn`]. A sign-in for a SharePoint library
//! (`Accounts.SignInForLibrary`) adds nothing itself: it ends ready to find the library with.

use std::collections::HashMap;

use k1drive_dbus::sign_in;
use k1drive_text::CloudService;
use zbus::OwnedObjectPath;

use crate::app_registration::AppRegistration;

/// What a sign-in of an adding is for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SignInPurpose {
    /// The drive of the person who signs in: the account is made once they have.
    #[default]
    OwnDrive,
    /// The OneDrive of the person of this account, which is a SharePoint library of theirs.
    OwnDriveOf(OwnedObjectPath),
    /// A SharePoint library, found and added with it: the person of this account signs in, or
    /// whoever does in the browser.
    Library(Option<OwnedObjectPath>),
}

/// What an adding asks `Accounts.SignIn`, `SignInBeside` or `SignInForLibrary` for: what it is for, the service,
/// the app registration, K1Drive's own when its client ID is empty, and the mode, read-only or
/// read-write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignInRequest {
    pub purpose: SignInPurpose,
    pub service: CloudService,
    pub registration: AppRegistration,
    pub mode: String,
}

/// An adding that added nothing, and not by the user's cancel: why, and what it asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedSignIn {
    pub why: String,
    pub request: SignInRequest,
}

/// What a sign-in the window asked for, waiting for the user in the browser, is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserSignIn {
    /// An account being added.
    Adding,
    /// A SharePoint library being added: the sign-in it is found with.
    Library,
    /// Sign In Again of an account signed out.
    Again,
    /// A switch to two-way sync: the user allows K1Drive to change the files.
    TwoWay,
    /// A change of app registration.
    Registration,
    /// The consent to reach all files: the files shared with the account and its organization's
    /// libraries.
    AllFiles,
}

/// Whether the service on the bus is this window's build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceBuild {
    Same,
    /// Another version or commit, or one too old to say: its calls may take other arguments.
    Other,
}

/// How an adding ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInEnd {
    /// The account at this path was made, and is in `List`.
    Added(String),
    /// The sign-in of this number is ready to find a SharePoint library with.
    Ready(u32),
    /// Nothing was added; with why, when it is not the user's cancel.
    NotAdded(Option<String>),
}

/// What the wait asks for next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInStep {
    /// Nothing yet.
    Wait,
    /// Open the sign-in page in the browser.
    Open(String),
    /// `Accounts.CancelSignIn` of this number.
    Cancel(u32),
    /// The sign-in of this number went through after Cancel was pressed: `Accounts.CancelSignIn`
    /// of it, and the adding is over.
    GiveUp(u32),
    /// The adding is over.
    End(SignInEnd),
}

/// A `SignInFinished`, kept until `SignIn`'s answer says whose it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Finished {
    outcome: String,
    message: String,
    account: String,
}

/// One adding of a OneDrive, numbered `attempt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInWait {
    pub attempt: u64,
    /// The number `SignIn` answered with; `None` until it answered.
    number: Option<u32>,
    /// What ended before `SignIn` answered, by number.
    early: HashMap<u32, Finished>,
    /// Cancel was pressed.
    cancel_requested: bool,
    /// Signed in: the account that waits for its row in `List`.
    awaited: Option<String>,
    /// The sign-in page, to copy.
    pub url: String,
    /// What it asked.
    pub request: SignInRequest,
}

/// Why an adding failed with no word of its own.
const NOT_ADDED: &str = "The account could not be added.";

/// Why `SignIn` failed when the service is another build than the window.
const OTHER_BUILD: &str =
    "The K1Drive service is another build than this window. Restart it with `systemctl --user restart k1drived`, then try again.";

impl SignInWait {
    pub fn new(attempt: u64, request: SignInRequest) -> Self {
        Self {
            attempt,
            number: None,
            early: HashMap::new(),
            cancel_requested: false,
            awaited: None,
            url: String::new(),
            request,
        }
    }

    /// It signs in with an app registration of the user's own.
    pub fn own_application(&self) -> bool {
        !self.request.registration.client_id.is_empty()
    }

    /// `SignIn` answered with the sign-in's number and its page.
    pub fn started(&mut self, number: u32, url: String, present: &dyn Fn(&str) -> bool) -> SignInStep {
        self.number = Some(number);
        // The daemon may have said how it ended before this answer came.
        let early = self.early.remove(&number);
        self.early.clear();
        if let Some(early) = early {
            return self.ended(number, early, present);
        }
        // A sign-in for a library with no page needs none: no SignInFinished follows.
        if url.is_empty() && matches!(self.request.purpose, SignInPurpose::Library(_)) {
            return self.ready(number);
        }
        if self.cancel_requested {
            return SignInStep::Cancel(number);
        }
        // Nor does one for the drive of someone who allowed enough already: its SignInFinished comes.
        if url.is_empty() {
            return SignInStep::Wait;
        }
        self.url = url.clone();
        SignInStep::Open(url)
    }

    /// `SignIn` failed, asked of a service of `service` build. A service of another build is
    /// said to be one, not by the call's error: it refuses the window's arguments in D-Bus words.
    pub fn failed(&mut self, error: &str, service: ServiceBuild) -> SignInStep {
        if self.cancel_requested {
            // Cancel was pressed first: nothing to cancel, and nothing to say.
            return SignInStep::End(SignInEnd::NotAdded(None));
        }
        let error = match service {
            ServiceBuild::Other => OTHER_BUILD,
            ServiceBuild::Same if error.is_empty() => NOT_ADDED,
            ServiceBuild::Same => error,
        };
        SignInStep::End(SignInEnd::NotAdded(Some(error.to_owned())))
    }

    /// `SignInFinished` of `number`: this adding's, an early one, or another client's.
    pub fn finished(&mut self, number: u32, outcome: &str, message: &str, account: &str, present: &dyn Fn(&str) -> bool) -> SignInStep {
        let finished = Finished { outcome: outcome.to_owned(), message: message.to_owned(), account: account.to_owned() };
        match self.number {
            None => {
                self.early.insert(number, finished);
                SignInStep::Wait
            }
            Some(own) if own == number && self.awaited.is_none() => self.ended(number, finished, present),
            Some(_) => SignInStep::Wait,
        }
    }

    /// The sign-in `number` can find libraries now.
    fn ready(&self, number: u32) -> SignInStep {
        if self.cancel_requested {
            SignInStep::GiveUp(number)
        } else {
            SignInStep::End(SignInEnd::Ready(number))
        }
    }

    fn ended(&mut self, number: u32, finished: Finished, present: &dyn Fn(&str) -> bool) -> SignInStep {
        match finished.outcome.as_str() {
            sign_in::SIGNED_IN => {
                // List changes before the signal is sent; waited for all the same.
                let shown = present(&finished.account);
                self.awaited = Some(finished.account.clone());
                if shown {
                    SignInStep::End(SignInEnd::Added(finished.account))
                } else {
                    SignInStep::Wait
                }
            }
            sign_in::READY => self.ready(number),
            sign_in::CANCELLED => SignInStep::End(SignInEnd::NotAdded(None)),
            sign_in::ALREADY_ADDED => {
                SignInStep::End(SignInEnd::NotAdded(Some(format!("This account is already added as {}.", finished.message))))
            }
            _ => {
                let error = if finished.message.is_empty() { NOT_ADDED.to_owned() } else { finished.message };
                SignInStep::End(SignInEnd::NotAdded(Some(error)))
            }
        }
    }

    /// `List` changed: the account signed in may be there now.
    pub fn listed(&self, present: &dyn Fn(&str) -> bool) -> SignInStep {
        match &self.awaited {
            Some(path) if present(path) => SignInStep::End(SignInEnd::Added(path.clone())),
            _ => SignInStep::Wait,
        }
    }

    /// Cancel was pressed.
    pub fn cancel(&mut self) -> SignInStep {
        self.cancel_requested = true;
        match self.number {
            // SignIn is still on its way: cancelled as soon as it has a number.
            None => SignInStep::Wait,
            // Signed in already; only its row has not come.
            Some(_) if self.awaited.is_some() => SignInStep::End(SignInEnd::NotAdded(None)),
            Some(number) => SignInStep::Cancel(number),
        }
    }

    /// `CancelSignIn` got no answer: nothing more will come.
    pub fn cancel_failed(&self, number: u32) -> SignInStep {
        if self.number == Some(number) && self.awaited.is_none() {
            SignInStep::End(SignInEnd::NotAdded(None))
        } else {
            SignInStep::Wait
        }
    }

    /// The daemon left the bus: its sign-in went with it, and it sends no `SignInFinished`.
    pub fn service_gone(&self) -> SignInStep {
        if self.cancel_requested {
            SignInStep::End(SignInEnd::NotAdded(None))
        } else {
            SignInStep::End(SignInEnd::NotAdded(Some(
                "The K1Drive service stopped before the account was added. Sign in again.".to_owned(),
            )))
        }
    }
}

#[cfg(test)]
mod tests;
