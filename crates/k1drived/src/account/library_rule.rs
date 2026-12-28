//! What the account's drive, a SharePoint library, was found to take: changes, or none by a rule
//! of its owner (`k1drive_cloud::LibraryReadOnly`). It is one more reason why an account runs
//! read-only (`WritesRefusal::Library`), so it goes into the account's state in the one change that
//! works the mode out ([`AccountService::update_with_mode`]).
//!
//! **State owned:** none: the last answer is `AccountSnapshot::library_rule`, and `account.json`'s
//! `library_rule` across a restart.
//!
//! **Answers for:** the folder's listing cycle asks, while `config.toml` says read-write, and tells
//! here what came. What stands after it is `k1drive_cloud::decide_library_rule_after`, as it is for a
//! library behind a shortcut (`sync_parts::shared_folder_states`).

use k1drive_cloud::{decide_library_rule_after, kept_library_rule, LibraryReadOnly, LibraryRuleRead};

use super::AccountService;
use crate::config::Mode;

impl AccountService {
    /// Whether the account's drive is a library to be written to, whose rules matter.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(super) fn wants_library_rule(&self) -> bool {
        self.config.write_standing(&self.id).is_some_and(|standing| standing.is_library && standing.mode == Mode::ReadWrite)
    }

    /// The folder's cycle asked for the rules of the library, and `read` came. A failure is logged when
    /// it is not the one before; it names no site.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(super) fn take_library_rule(&self, read: &LibraryRuleRead) {
        let failure = read.as_ref().err().map(ToString::to_string);
        let said_before = std::mem::replace(&mut *crate::panic::lock(&self.library_rule_failure), failure.clone());
        if let Some(failure) = failure.filter(|failure| said_before.as_ref() != Some(failure)) {
            tracing::warn!("the account {:?}: whether its library takes changes could not be read: {failure}", self.id);
        }
        let before = self.state.get().library_rule;
        let rule = decide_library_rule_after(before, read);
        if rule != before {
            tracing::info!("the account {:?}: its library takes changes: {}", self.id, rule.map_or("yes", LibraryReadOnly::as_str));
            self.update_with_mode(|s| s.library_rule = rule);
        }
        if let Ok(rule) = read {
            self.save_cache(|info| kept_library_rule(*rule).clone_into(&mut info.library_rule));
        }
    }
}
