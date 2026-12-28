//! Why a SharePoint library, or a folder in one, that is to be synced both ways is read-only all the
//! same ([`LibraryReadOnly`]): the person may only view it; or a setting of the library keeps a file
//! sent to it from the others until someone checks it in, approves or publishes it, which K1Drive
//! does for nobody (#70). And how the reading of these may fail ([`LibraryRuleUnread`]).
//!
//! **State owned:** none.
//!
//! **Tested without the rest:**
// test: each_reason_is_read_back_from_its_word

/// Why the library is read-only: the person's rights, a rule its owner set, or that neither is known.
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
    /// SharePoint gave no answer yet.
    NotChecked,
    /// SharePoint answered, and did not say what the rules are.
    NotSaid,
}

impl LibraryReadOnly {
    pub const ALL: [LibraryReadOnly; 6] = [Self::ViewOnly, Self::CheckOut, Self::Approval, Self::Drafts, Self::NotChecked, Self::NotSaid];

    /// Its word on D-Bus (`Account.LibraryReadOnly`) and in `account.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ViewOnly => "view-only",
            Self::CheckOut => "check-out",
            Self::Approval => "approval",
            Self::Drafts => "drafts",
            Self::NotChecked => "not-checked",
            Self::NotSaid => "not-said",
        }
    }

    /// The reason whose word is `word`; `None` for any other, the empty one of a library that takes
    /// changes among them.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == word)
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

#[cfg(test)]
mod tests;
