//! Why a SharePoint library, or a folder in one, that is to be synced both ways is read-only all the
//! same ([`LibraryReadOnly`]): the person may only view it; or a setting of the library keeps a file
//! sent to it from the others until someone checks it in, approves or publishes it, which K1Drive
//! does for nobody (#70); or K1Drive was not allowed to change its files. And how the reading of these may fail ([`LibraryRuleUnread`]).
//!
//! **State owned:** none.
//!
//! **Tested without the rest:**
// test: each_reason_is_read_back_from_its_word
// test: what_a_reading_says_of_the_library_stands_until_another_answer
// test: a_library_set_to_read_only_keeps_a_reason_sharepoint_gave_and_nothing_else
// test: the_last_answer_is_read_back_as_it_was_kept

/// Why the library is read-only: the person's rights, a rule its owner set, what K1Drive was allowed,
/// or that none of these is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryReadOnly {
    /// The person may not add files or may not change them.
    ViewOnly,
    /// A file is checked out before it is changed.
    CheckOut,
    /// Every change is approved before the others see it.
    Approval,
    /// A new version is a draft, which is hidden from the library's readers.
    Drafts,
    /// K1Drive was not allowed to change files in libraries. What the person may do is not known then:
    /// SharePoint counts their rights within what the app was allowed.
    WritesNotGranted,
    /// SharePoint gave no answer yet.
    NotChecked,
    /// SharePoint answered, and did not say what the rules are.
    NotSaid,
}

impl LibraryReadOnly {
    pub const ALL: [LibraryReadOnly; 7] =
        [Self::ViewOnly, Self::CheckOut, Self::Approval, Self::Drafts, Self::WritesNotGranted, Self::NotChecked, Self::NotSaid];

    /// Its word on D-Bus (`Account.LibraryReadOnly`) and in `account.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ViewOnly => "view-only",
            Self::CheckOut => "check-out",
            Self::Approval => "approval",
            Self::Drafts => "drafts",
            Self::WritesNotGranted => "writes-not-granted",
            Self::NotChecked => "not-checked",
            Self::NotSaid => "not-said",
        }
    }

    /// The reason whose word is `word`; `None` for any other, the empty one of a library that takes
    /// changes among them.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == word)
    }

    /// Whether two-way sync cannot be turned on: SharePoint gave the reason. Of a library it said
    /// nothing of, nobody knows that it could not be, and what K1Drive was not allowed is asked for by
    /// turning it on.
    pub fn rules_out_two_way_sync(self) -> bool {
        match self {
            Self::ViewOnly | Self::CheckOut | Self::Approval | Self::Drafts => true,
            Self::WritesNotGranted | Self::NotChecked | Self::NotSaid => false,
        }
    }
}

/// Why the rules of a library were not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LibraryRuleUnread {
    /// No answer came, or one that asks to try again: the network, a server's failure, a token
    /// that could not be had.
    #[error("no answer: {0}")]
    Unanswered(String),
    /// The answer was a refusal, or none that can be read.
    #[error("{0}")]
    NotSaid(String),
}

/// What a reading of a library's rule came to: why the library takes no changes, `None` when it does.
pub type LibraryRuleRead = Result<Option<LibraryReadOnly>, LibraryRuleUnread>;

/// The word kept of a library that takes changes.
const TAKES_CHANGES: &str = "none";

/// The word `rule`, the last answer about a library, is kept as over a restart.
pub fn kept_library_rule(rule: Option<LibraryReadOnly>) -> &'static str {
    rule.map_or(TAKES_CHANGES, LibraryReadOnly::as_str)
}

/// The rule kept as `word`: a library with none is not checked yet.
pub fn library_rule_from_kept(word: &str) -> Option<LibraryReadOnly> {
    match word {
        TAKES_CHANGES => None,
        word => Some(LibraryReadOnly::from_word(word).unwrap_or(LibraryReadOnly::NotChecked)),
    }
}

/// What holds of the library after `read`, with `before` it: the last answer stands when the next
/// one does not come, or says nothing; with none before it, the library is not written to.
pub fn decide_library_rule_after(before: Option<LibraryReadOnly>, read: &LibraryRuleRead) -> Option<LibraryReadOnly> {
    match (read, before) {
        (Ok(rule), _) => *rule,
        (Err(LibraryRuleUnread::NotSaid(_)), Some(LibraryReadOnly::NotChecked)) => Some(LibraryReadOnly::NotSaid),
        (Err(_), before) => before,
    }
}

/// What is kept of `rule` while the person has the library read-only: a reason SharePoint gave. Any
/// other is as good as none, so that two-way sync, once turned on, asks before it sends.
pub fn library_rule_while_read_only(rule: Option<LibraryReadOnly>) -> Option<LibraryReadOnly> {
    rule.filter(|reason| reason.rules_out_two_way_sync()).or(Some(LibraryReadOnly::NotChecked))
}

/// [`decide_library_rule_after`] of a library the person has read-only. A refusal takes the reason
/// before it away: a sign-in that may only read may be refused the question always, and an old
/// reason would keep two-way sync from being turned on for good.
pub fn decide_library_rule_after_while_read_only(before: Option<LibraryReadOnly>, read: &LibraryRuleRead) -> Option<LibraryReadOnly> {
    library_rule_while_read_only(match read {
        Ok(rule) => *rule,
        Err(LibraryRuleUnread::Unanswered(_)) => before,
        Err(LibraryRuleUnread::NotSaid(_)) => None,
    })
}

#[cfg(test)]
mod tests;
