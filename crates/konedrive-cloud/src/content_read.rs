//! A read of a file's bytes ([`ContentRead`] over a [`ByteRange`]), and the hash a content is
//! told by ([`ContentHasher`]).
//!
//! **State owned:** a hasher's state, the bytes it took so far.
//!
//! **Tested without the rest:** nothing to test here: a hasher is its kind's, tested with it
//! (OneDrive's QuickXorHash in `konedrive-onedrive`).

use std::any::Any;

use tokio::io::AsyncRead;

use crate::cloud_item::{CloudContent, ContentHash};

/// The bytes asked of a content: from `from`, up to `end` (not included), or to the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub from: u64,
    pub end: Option<u64>,
}

impl ByteRange {
    /// The whole content.
    pub const WHOLE: Self = Self { from: 0, end: None };
}

/// A content's bytes as the service serves them.
pub struct ContentRead {
    /// The offset the first byte of `stream` belongs at: `from` where the service served the
    /// range, 0 where it served the whole content.
    pub served_from: u64,
    /// The content the bytes are of, where the read said it: the caller compares it with the
    /// one it asked for, and another is no error of the service's.
    pub content: Option<CloudContent>,
    pub stream: Box<dyn AsyncRead + Send + Unpin>,
}

/// A hash of the drive's [`HashKind`](crate::cloud_capabilities::HashKind), taken of bytes in
/// order. Where the kind allows (QuickXorHash), a hasher of a part that begins at an offset
/// ([`CloudDrive::content_hasher_at`](crate::cloud_drive::CloudDrive::content_hasher_at))
/// is combined with the others into the hash of the whole.
pub trait ContentHasher: Send + Sync {
    /// Takes the next bytes.
    fn update(&mut self, bytes: &[u8]);
    /// The hash of every byte taken so far.
    fn finish(&self) -> ContentHash;
    /// Takes in `part`, a hasher of the same kind of another part of the content. A part of
    /// another kind is a fault of the caller's.
    fn combine(&mut self, part: &dyn ContentHasher);
    /// The hasher as `Any`, so that [`combine`](Self::combine) reads a part of its own kind.
    fn as_any(&self) -> &dyn Any;
}
