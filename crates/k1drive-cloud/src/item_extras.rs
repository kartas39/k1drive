//! What a service may offer of an item beyond its content, each optional
//! ([`CloudError::Unsupported`](crate::cloud_error::CloudError::Unsupported) where it has none):
//! a thumbnail ([`Thumbnail`]), the revisions of a file ([`FileRevision`]) and how a restore of
//! one ended ([`RevisionRestore`], [`RestoreGate`]), and a channel that says when the drive changed
//! ([`PushChannel`], [`PushHeard`]).
//!
//! **State owned:** none; values the implementation makes of an answer.
//!
//! **Tested without the rest:** nothing to test: no function decides here.

use async_trait::async_trait;

/// The size of a thumbnail asked for: its longer side, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThumbnailSize {
    pub pixels: u32,
}

/// What the service answered for a thumbnail, once the answer is final for this version of
/// the item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Thumbnail {
    /// The thumbnail's bytes, not yet decoded.
    Image(Vec<u8>),
    /// The service has none, or one too large to take.
    None,
    /// The service will not make one: why, as it said.
    Refused(String),
}

/// The service's id of a revision of a file: what a restore names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionId(String);

impl RevisionId {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One revision of a file, as the service describes it. Each field but the id may be missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRevision {
    pub id: RevisionId,
    /// When the revision was saved, in Unix seconds.
    pub modified_at: Option<i64>,
    /// Who saved it, as the service names them.
    pub modified_by: Option<String>,
    /// Its size in bytes.
    pub size: Option<u64>,
}

/// Asked by `CloudDrive::restore_revision` right before each part it sends, where the service
/// restores a revision by sending it as the file's new content (Google Drive): the one request of
/// an empty revision too. A restore so may take minutes, and what the person did meanwhile — a
/// pause, a save of the file here, a switch to read-only — still counts. A service that restores
/// by one request (OneDrive) never asks.
#[async_trait]
pub trait RestoreGate: Send + Sync {
    /// Whether the part, read and ready, may be sent. After `false` nothing more is sent, and
    /// the file's content in the cloud is as it was: a service that sends the content takes it
    /// only with its last part.
    async fn may_send_part(&self) -> bool;
}

/// How a restore of a revision that met no error ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionRestore {
    /// The revision is the file's content now.
    Made,
    /// The [`RestoreGate`] said no: the file's content is as it was.
    Stopped,
}

/// The words of a restore's `CloudError::Transient` whose request may have gone through: the
/// one request of a restore, or the last part of its content, whose answer was lost. Every other
/// `Transient` of a restore says that nothing was restored.
pub const MAY_HAVE_BEEN_RESTORED: &str = "the version may have been restored all the same";

/// What a restore's `CloudError::Transient` says when nothing of it went through.
pub const NOTHING_RESTORED: &str = "nothing was restored";

/// What a [`PushChannel`] heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushHeard {
    /// The drive changed, or may have changed unheard (the channel was renewed): a listing
    /// is due.
    Change,
    /// The service says the channel is alive, and nothing changed.
    Alive,
}

/// A channel over which the service says that the drive changed: OneDrive's notification
/// socket. Whoever holds it lists the changes when it speaks; while it is up, the listing
/// waits longer between cycles of its own. The channel keeps itself open: it renews what
/// the service gives for a time, and opens again when the account's proxy changes.
#[async_trait]
pub trait PushChannel: Send {
    /// What the channel hears next; `Err` with why when it ended: a new one is asked for
    /// then.
    async fn hear(&mut self) -> Result<PushHeard, String>;
    /// Where the channel goes to, for the journal.
    fn host(&self) -> String;
    /// Closes the channel, as the service asks to be told.
    async fn close(self: Box<Self>);
}
