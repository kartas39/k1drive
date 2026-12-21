//! The revisions of a file in Google Drive: the list, the current one first
//! ([`order_revisions`]), and a restore of one ([`GoogleDrive::restore_parts`]). Drive v3 has no
//! request that restores a revision, so its bytes are downloaded and uploaded as the file's new
//! content, a part at a time, through an upload session into the file, under the same guard as
//! any upload into it: read just before the session opens, and again before the last part, which
//! is when Google takes the content. Each byte so crosses the network twice.
//!
//! A part is held whole ([`RevisionPart`]), where every other transfer streams it: the gate, and
//! for the last part the MD5 of all the bytes, are asked after the part is read and right before
//! it is sent. Streamed from the download into the upload, a part would be on its way before
//! either is known. One part is at most `UPLOAD_PART_SIZE` (10 MiB), allocated once at its length
//! and dropped before the next one is asked for; no slot of the transfer pool is taken, as a
//! person waits for the restore, but the pool counts its bytes.
//!
//! The restored content's time is that of the restore: the file's content changed then, and a
//! backup or a build that compares times would miss the change were it the version's own time.
//!
//! Measured on 2026-12-20, against a test account: `revisions.list` gives the head too, ordered
//! by `modifiedTime`, oldest first, which is the time sent with each upload and not the order
//! of the writes; every revision has its `size` and `md5Checksum`; a revision seconds old,
//! unmarked, downloads whole (`200`) and by a range (`206`).
//!
//! **State owned:** none beyond the one call: the guard, where the session stands, the bytes
//! hashed so far and one part's bytes. Nothing on disk, so nothing is left after a crash: a
//! session left open holds nothing at Google and ends in a week.
//!
//! **Tested without the rest:**
// test: the_current_revision_is_first_and_the_rest_newest_first
// test: a_files_revisions_are_listed_every_page_the_current_one_first
// test: a_revision_is_restored_part_by_part_under_the_contents_guard
// test: a_gate_that_says_no_stops_the_restore_before_the_next_part
// test: a_part_whose_answer_is_lost_goes_on_from_where_the_session_stands
// test: a_part_google_took_less_of_goes_on_from_where_it_stopped
// test: a_last_part_whose_answer_is_lost_and_not_told_may_have_been_restored
// test: a_last_part_whose_answer_is_lost_is_made_when_the_session_says_so
// test: a_session_that_goes_no_further_or_past_the_end_ends_the_restore_with_nothing_restored
// test: bytes_that_are_not_the_versions_are_never_sent_as_its_last_part
// test: a_version_google_gives_out_only_marked_is_refused_with_the_persons_step
// test: a_throttled_part_ends_the_restore_and_a_gone_version_is_not_found
// test: a_rename_during_the_restore_does_not_end_it
// test: a_file_changed_since_its_versions_were_read_is_never_restored
// test: a_file_changed_during_the_restore_is_not_given_its_last_part
// test: an_empty_version_is_sent_whole_and_a_lost_answer_is_read_once
// test: a_part_is_read_as_slices_at_its_place_in_the_version

use std::sync::Arc;
use std::time::SystemTime;

use async_trait::async_trait;
use bytes::Bytes;
use k1drive_cloud::timestamps::parse_rfc3339;
use k1drive_cloud::upload_part::{ContentNotRead, UploadContent};
use k1drive_cloud::{
    CloudDrive, CloudError, CloudItemId, ContentHash, ContentHasher, FileRevision, RestoreGate, RevisionId, RevisionRestore, UploadPart, UploadSession, UploadTarget, WriteKind, WritePrecondition, MAY_HAVE_BEEN_RESTORED,
    NOTHING_RESTORED,
};
use serde_json::Value;
use tokio::io::AsyncReadExt;

use super::{session_error, to_cloud_error, GoogleDrive};
use crate::drive_api::file_resource::RevisionResource;
use crate::drive_api::uploads::SessionAnswer;
use crate::drive_api::writes::ContentTarget;
use crate::md5_hasher::Md5Hasher;

impl GoogleDrive {
    /// The revisions Google lists of the file `item`, the current one first.
    pub(super) async fn list_file_revisions(&self, item: &CloudItemId) -> Result<Vec<FileRevision>, CloudError> {
        let file = self.read_live(item).await?;
        let revisions = self.client.list_revisions(item.as_str()).await.map_err(to_cloud_error)?;
        Ok(order_revisions(revisions, file.head_revision_id.as_deref()))
    }

    /// `revision` made the content of the file `item` while it is what `precondition` says, sent
    /// in parts of `part_size` bytes. A `Transient` says whether the version may have been
    /// restored all the same.
    pub(super) async fn restore_parts(&self, item: &CloudItemId, revision: &RevisionId, precondition: &WritePrecondition, gate: &dyn RestoreGate, part_size: u64) -> Result<RevisionRestore, CloudError> {
        self.restore_guarded(item, revision, precondition, gate, part_size).await.map_err(|error| match error {
            CloudError::Transient(why) if !why.ends_with(MAY_HAVE_BEEN_RESTORED) && !why.ends_with(NOTHING_RESTORED) => restore_broken(why, false),
            other => other,
        })
    }

    async fn restore_guarded(&self, item: &CloudItemId, revision: &RevisionId, precondition: &WritePrecondition, gate: &dyn RestoreGate, part_size: u64) -> Result<RevisionRestore, CloudError> {
        let state = self.read_before_content(item, precondition).await?;
        // From here on the content alone guards the restore, as it does any upload into the
        // file: a rename in Google Drive during a long restore does not end it.
        let head = state.content.and_then(|content| content.content_tag).ok_or_else(|| CloudError::Failed("Google Drive gave no revision of the file's content".into()))?;
        let guard = WritePrecondition { cloud_content_tag: Some(head), ..WritePrecondition::default() };
        let found = self.client.get_revision(item.as_str(), revision.as_str()).await.map_err(to_cloud_error)?;
        let (Some(size), Some(md5)) = (found.size, found.md5_checksum) else {
            return Err(CloudError::Failed("Google Drive did not say the size and the MD5 of this version".into()));
        };
        let restored = Restored { item, revision, guard: &guard, md5: ContentHash::new(md5), size, mtime: now() };
        match size {
            0 => self.restore_empty(&restored, gate).await,
            _ => self.restore_by_session(&restored, gate, part_size).await,
        }
    }

    /// An empty version, sent whole as an empty file is: a session takes no part of no bytes.
    /// An answer lost is read once: the file has no bytes in another revision than the one the
    /// guard read when it went through.
    async fn restore_empty(&self, restored: &Restored<'_>, gate: &dyn RestoreGate) -> Result<RevisionRestore, CloudError> {
        self.read_before_write(restored.item, restored.guard, WriteKind::Content).await?;
        if !gate.may_send_part().await {
            return Ok(RevisionRestore::Stopped);
        }
        let metadata = Value::Object(Self::timed(restored.mtime));
        let why = match self.client.send_whole(ContentTarget::Existing { id: restored.item.as_str() }, &metadata, &[]).await.map_err(to_cloud_error) {
            Ok(_) => return Ok(RevisionRestore::Made),
            Err(CloudError::Transient(why)) => why,
            Err(other) => return Err(other),
        };
        let Ok(file) = self.read_live(restored.item).await else {
            return Err(restore_broken(why, true));
        };
        let is_empty = file.md5_checksum.map(ContentHash::new) == Some(Md5Hasher::of(&[]));
        let is_another_revision = restored.guard.cloud_content_tag.as_ref().map(|tag| tag.as_str()) != file.head_revision_id.as_deref();
        match is_empty && is_another_revision {
            true => Ok(RevisionRestore::Made),
            false => Err(restore_broken(why, false)),
        }
    }

    /// A version of bytes, through a session: each part read whole from the revision, then
    /// sent. A lost answer is asked of the session once; what it says is taken as the part's
    /// own answer, and each round goes forward or ends the restore.
    async fn restore_by_session(&self, restored: &Restored<'_>, gate: &dyn RestoreGate, part_size: u64) -> Result<RevisionRestore, CloudError> {
        let size = restored.size;
        let target = UploadTarget::Existing { item: restored.item.clone(), precondition: restored.guard.clone() };
        let UploadSession { address, .. } = self.open_upload(&target, size, restored.mtime).await?;
        let (mut offset, mut hasher, mut hashed_to) = (0_u64, Md5Hasher::new(), 0_u64);
        loop {
            let end = offset.saturating_add(part_size).min(size);
            let last = end == size;
            let bytes = self.read_revision_part(restored, offset, end).await?;
            // Bytes Google took less of are read again and not hashed again.
            if end > hashed_to {
                hasher.update(&bytes[(hashed_to - offset) as usize..]);
                hashed_to = end;
            }
            if last {
                if hasher.finish() != restored.md5 {
                    return Err(CloudError::Failed("what Google Drive sent of the version is not its content".into()));
                }
                self.read_before_write(restored.item, restored.guard, WriteKind::Content).await?;
            }
            // Asked last, with nothing but the send after it: each read before may have waited
            // minutes for Google, and what the person did meanwhile still counts.
            if !gate.may_send_part().await {
                return Ok(RevisionRestore::Stopped);
            }
            let part = UploadPart::new(Arc::new(RevisionPart { offset, bytes }), offset, end - offset).ok_or_else(|| CloudError::Failed("a part of no bytes".into()))?;
            let answer = match self.client.send_session_part(&address, size, &part).await.map_err(session_error) {
                Ok(answer) => answer,
                Err(CloudError::Transient(why)) => match self.client.session_status(&address, size).await.map_err(session_error) {
                    Ok(answer) => answer,
                    Err(_) => return Err(restore_broken(why, last)),
                },
                Err(CloudError::UploadSessionEnded) => return Err(restore_broken("Google Drive ended the upload session".into(), false)),
                Err(other) => return Err(other),
            };
            match answer {
                SessionAnswer::Done(_) => return Ok(RevisionRestore::Made),
                SessionAnswer::More { next_offset } if next_offset > offset && next_offset <= end && next_offset < size => offset = next_offset,
                SessionAnswer::More { next_offset } => return Err(restore_broken(format!("Google Drive had {next_offset} bytes of the version after the part {offset}..{end} was sent"), false)),
            }
        }
    }

    /// The bytes `offset..end` of the revision, read whole.
    async fn read_revision_part(&self, restored: &Restored<'_>, offset: u64, end: u64) -> Result<Bytes, CloudError> {
        let download = self.client.download_revision(restored.item.as_str(), restored.revision.as_str(), offset, end).await.map_err(to_cloud_error)?;
        if download.served_from != offset {
            return Err(CloudError::Transient(format!("Google Drive sent the version from {} when asked from {offset}", download.served_from)));
        }
        let length = (end - offset) as usize;
        let mut bytes = Vec::with_capacity(length);
        let mut stream = download.stream;
        stream.read_to_end(&mut bytes).await.map_err(|e| CloudError::Transient(format!("reading the version from Google Drive: {e}")))?;
        if bytes.len() != length {
            return Err(CloudError::Transient(format!("Google Drive sent {} of the {length} bytes of the version asked for", bytes.len())));
        }
        Ok(Bytes::from(bytes))
    }
}

/// What a restore is of: the file, the version and what Google says of it, the guard and the
/// time the restored content is given.
struct Restored<'a> {
    item: &'a CloudItemId,
    revision: &'a RevisionId,
    guard: &'a WritePrecondition,
    md5: ContentHash,
    size: u64,
    mtime: i64,
}

/// A restore broken by `why`, which may have been made where the request whose answer was lost
/// was the one Google takes the content with.
fn restore_broken(why: String, may_be_made: bool) -> CloudError {
    CloudError::Transient(format!("{why}; {}", if may_be_made { MAY_HAVE_BEEN_RESTORED } else { NOTHING_RESTORED }))
}

/// The revisions Google lists, as the trait gives them: `head`, the file's current content,
/// first, whatever its time; the rest by their time, newest first, those with none last.
pub(super) fn order_revisions(revisions: Vec<RevisionResource>, head: Option<&str>) -> Vec<FileRevision> {
    let mut listed: Vec<(bool, FileRevision)> = revisions
        .into_iter()
        .map(|revision| {
            let is_head = head == Some(revision.id.as_str());
            let modified_at = revision.modified_time.as_deref().and_then(parse_rfc3339);
            let modified_by = revision.last_modifying_user.map(|user| user.display_name).filter(|name| !name.is_empty());
            (is_head, FileRevision { id: RevisionId::new(revision.id), modified_at, modified_by, size: revision.size })
        })
        .collect();
    listed.sort_by(|(a_head, a), (b_head, b)| b_head.cmp(a_head).then_with(|| b.modified_at.is_some().cmp(&a.modified_at.is_some())).then_with(|| b.modified_at.cmp(&a.modified_at)));
    listed.into_iter().map(|(_, revision)| revision).collect()
}

/// One part's bytes, at their place in the version: a read answers a slice of them.
struct RevisionPart {
    offset: u64,
    bytes: Bytes,
}

#[async_trait]
impl UploadContent for RevisionPart {
    async fn read(&self, offset: u64, len: usize) -> Result<Bytes, ContentNotRead> {
        let start = offset.checked_sub(self.offset).and_then(|start| usize::try_from(start).ok()).filter(|start| start.checked_add(len).is_some_and(|end| end <= self.bytes.len()));
        start.map(|start| self.bytes.slice(start..start + len)).ok_or(ContentNotRead::Changed)
    }
}

/// Now, in Unix seconds.
fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

#[cfg(test)]
mod tests;
