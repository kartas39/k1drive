//! What a write of an item carries: what the item must still be ([`WritePrecondition`]), where
//! a content goes ([`UploadTarget`]) and the session it goes through ([`UploadSession`],
//! [`UploadPartAnswer`]), and a move ([`ItemMove`]).
//!
//! **State owned:** none; values a step makes of its row and the implementation of an answer.
//!
//! **Tested without the rest:** nothing to test: no function decides here.

use crate::cloud_item::{CloudItemId, CloudItemState, ContentTag, ItemTag};

/// What the item must still be for a write to be made, as the step's row knows it. An
/// implementation enforces it in the request where the service can, and by reading the item
/// just before the write where it cannot (`docs/design/cloud-services.md` §4); a write it
/// does not hold for is [`CloudError::ItemChanged`](crate::cloud_error::CloudError::ItemChanged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WritePrecondition {
    /// The item's tag the step was planned from.
    pub item_tag: Option<ItemTag>,
    /// The content tag of the item's cloud version, as the row knows it.
    pub cloud_content_tag: Option<ContentTag>,
    /// The content tag of the content the two sides agreed on.
    pub synced_content_tag: Option<ContentTag>,
}

/// Where an uploaded content goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadTarget {
    /// A new file of the name in the directory: refused where the name is taken.
    NewFile { parent: CloudItemId, name: String },
    /// The content of a file the service has, while it is what `precondition` says.
    Existing { item: CloudItemId, precondition: WritePrecondition },
}

/// An upload session the service opened: where its parts go, and until when it is kept. The
/// address is a credential: it is never logged whole.
#[derive(Clone, PartialEq, Eq)]
pub struct UploadSession {
    pub address: String,
    /// When the service ends the session by itself, Unix seconds, where it said.
    pub expires_at: Option<i64>,
}

impl std::fmt::Debug for UploadSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadSession").field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// What the service answered a part of an upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadPartAnswer {
    /// The session wants more, from this offset.
    More { next_offset: u64 },
    /// The content is whole: the item as the service has it now.
    Done(Box<CloudItemState>),
}

/// What a move changes of an item: any of a new name, a new directory, a new time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemMove {
    pub name: Option<String>,
    pub parent: Option<CloudItemId>,
    /// The content's time to set, Unix seconds.
    pub mtime: Option<i64>,
}
