//! The restore of a file's earlier revision (issue #64), as the daemon sends it
//! (`konedrive_graph::drive::DriveClient::restore_revision`): one `POST …/versions/{id}/restoreVersion`
//! with no body, guarded by the file's eTag. A file in the run folder is written three times,
//! its revisions are listed, and the oldest is restored twice: first with the eTag of the first
//! write, then with the current one. What is recorded is what the daemon's restore assumes, and
//! what would let it drop the read of the eTag it makes just before the restore
//! (limitations log F305): whether OneDrive refuses the stale guard `412`, what it answers the
//! restore, whether the file then has the revision's content and a new cTag, whether the content
//! it replaced is one more revision, and whether the delta feed brings the new cTag.

use konedrive_graph::drive::{DriveItem, WriteError};

use super::{follow, quickxor, show, Outcome, Run, T0};
use Outcome::{Fail, Manual, Pass};

impl Run {
    /// The restore check alone (`--only revisions`).
    pub async fn revisions(&mut self) -> Vec<(&'static str, Outcome)> {
        let mut done = Vec::new();
        if self.guard.refused().is_none() {
            let outcome = self.restored_revision().await;
            show(RESTORE, &outcome);
            done.push((RESTORE, outcome));
        }
        done
    }

    /// A restore with a stale eTag is refused `412`; one with the current eTag makes the oldest
    /// revision the file's content, with a new cTag, one more revision, and the new cTag in the
    /// delta feed. A stale guard that goes through, or a cTag that stays, ends `LOOK`: the daemon's
    /// restore is built on them.
    pub(super) async fn restored_revision(&mut self) -> Outcome {
        // Three sizes, so that a revision's size says which write it is.
        let contents = [self.content(1000), self.content(2000), self.content(3000)];
        let first = step!("revisions.bin", self.put("revisions.bin", contents[0].clone(), T0).await);
        let stale = first.e_tag.clone().unwrap_or_default();
        let second = step!("the second write", self.replace(&first.id, &stale, contents[1].clone(), T0 + 60).await);
        let etag = second.e_tag.clone().unwrap_or_default();
        step!("the third write", self.replace(&first.id, &etag, contents[2].clone(), T0 + 120).await);

        let listed = step!("the revisions", self.drive.list_revisions(&first.id).await);
        let Some(oldest) = listed.last().filter(|_| listed.len() >= 2) else {
            return Fail(format!("OneDrive lists {} revisions after three writes", listed.len()));
        };
        let Some(restored_content) = contents.iter().find(|content| oldest.size == Some(content.len() as u64)) else {
            return Fail(format!("the oldest revision {} has {:?} bytes: none of the three writes", oldest.id, oldest.size));
        };
        let before = step!("the file before the restore", self.drive.item(&first.id).await);
        let current = before.e_tag.clone().unwrap_or_default();

        let stale_guard = match self.drive.restore_revision(&first.id, &oldest.id, &stale).await {
            Err(WriteError::Changed) => "a restore with the eTag of the first write was refused 412".to_owned(),
            Ok(()) => {
                return Manual(format!(
                    "a restore of revision {} with the eTag of the first write went through (answered {}): If-Match is not \
                     honoured on restoreVersion, so the daemon's read of the eTag before it stays",
                    oldest.id,
                    self.status()
                ))
            }
            Err(e) => return Fail(format!("the restore with the eTag of the first write: {e}")),
        };
        step!("the restore with the current eTag", self.drive.restore_revision(&first.id, &oldest.id, &current).await);
        let answered = self.status();

        let restored = match self.restored(&first.id, &quickxor(restored_content)).await {
            Ok(restored) => restored,
            Err(why) => return Fail(format!("{stale_guard}; the restore was answered {answered}, but {why}")),
        };
        self.note(&restored);
        let after = step!("the revisions after the restore", self.drive.list_revisions(&first.id).await);
        let more = after.len() as i64 - listed.len() as i64;
        let delta = self.delta_has(&first.id, restored.c_tag.as_deref()).await;
        let record = format!(
            "{stale_guard}; with the current one revision {} was restored, answered {answered}; the file has its content; \
             {} revisions before, {} after; cTag {:?} → {:?}; {delta}",
            oldest.id,
            listed.len(),
            after.len(),
            before.c_tag,
            restored.c_tag
        );
        if more != 1 || !delta.starts_with("the delta feed has") {
            return Fail(record);
        }
        if restored.c_tag.is_none() || restored.c_tag == before.c_tag {
            return Manual(format!("{record}: the cTag did not change, so a listing may not see the restore"));
        }
        Pass(record)
    }

    /// The status of the last answer through the proxy, as words.
    fn status(&self) -> String {
        self.guard.last_status().map_or_else(|| "with no status".to_owned(), |status| status.to_string())
    }

    /// The file once its content hashes to `hash`, read a few times over the delta wait: a
    /// restore OneDrive answers before it is done shows a moment later.
    async fn restored(&self, id: &str, hash: &str) -> Result<DriveItem, String> {
        const ATTEMPTS: u32 = 6;
        let mut last = None;
        for attempt in 1..=ATTEMPTS {
            let item = self.drive.item(id).await.map_err(|e| format!("reading the file after it: {e}"))?;
            if item.quick_xor_hash() == Some(hash) {
                return Ok(item);
            }
            last = item.quick_xor_hash().map(str::to_owned);
            if attempt < ATTEMPTS {
                tokio::time::sleep(self.delta_wait / ATTEMPTS).await;
            }
        }
        Err(format!("the file's hash is {last:?}, not the revision's {hash}"))
    }

    /// Whether the delta feed from the start of the run has the file with `c_tag`, read a few
    /// times over the delta wait.
    async fn delta_has(&self, id: &str, c_tag: Option<&str>) -> String {
        const ATTEMPTS: u32 = 6;
        let mut seen = None;
        for attempt in 1..=ATTEMPTS {
            match follow(&self.drive, &self.delta_link).await {
                Ok(latest) => {
                    seen = latest.get(id).map(|item| item.c_tag.clone());
                    if seen.as_ref().is_some_and(|tag| tag.as_deref() == c_tag) {
                        return "the delta feed has the new cTag".to_owned();
                    }
                }
                Err(e) => return format!("the delta feed could not be read: {e}"),
            }
            if attempt < ATTEMPTS {
                tokio::time::sleep(self.delta_wait / ATTEMPTS).await;
            }
        }
        match seen {
            Some(tag) => format!("the delta feed shows the file with cTag {tag:?}"),
            None => "the delta feed does not show the file".to_owned(),
        }
    }
}

pub const RESTORE: &str = "a revision is restored under its eTag, and what the restore changes";
