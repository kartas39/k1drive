//! "Always keep on this device": pins put on and taken off. A pin is a row of the folder's
//! tree store, kept by its mount, which downloads what a pin keeps. The mark is written first and
//! the downloads follow, so a crash in between loses nothing: the plan of the next start finds the
//! pinned files that are not on disk.

use std::path::PathBuf;

use super::FileCalls;
use crate::account_folder::SyncError;

impl FileCalls {
    /// `Pin(paths)`, "Always keep on this device": a pin holds for each path — a file, a
    /// folder, or the folder itself — from now on, and every file under it that is not
    /// downloaded is downloaded; how many paths this call changed a mark for.
    ///
    /// A folder is pinned whole: an exception or a pin below it comes off. A path a folder
    /// above it pins gets no mark of its own, and loses the exception it had. The mark is
    /// written first and the downloads follow, so a crash in between loses nothing: the
    /// next sweep finds them. Every path is checked before any is pinned: one outside the
    /// folder, or one cloud has no item for, refuses the call.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn pin(&self, paths: &[PathBuf]) -> Result<u32, SyncError> {
        self.check_pinnable(paths).await?;
        self.set_pins(paths, true).await
    }

    /// What `Pin`, `Unpin` and `FreeUp` check of every path before they change anything,
    /// on its own: each path is an item of the folder. `Files` asks every account whose
    /// folder a call's paths are in first, so that a call that spans accounts is refused
    /// as a whole or not at all.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn check_pinnable(&self, paths: &[PathBuf]) -> Result<(), SyncError> {
        let mount = self.require_mount()?;
        for path in paths {
            mount.files_interface().find_path_status(path).await?;
        }
        Ok(())
    }

    /// `Unpin(paths)`, unchecking "Always keep on this device": no pin holds for each path
    /// from now on — its files stay downloaded, and the plan gives up its downloads of the
    /// files no pin holds any more, but those a program asked for too. How many paths this
    /// call changed a mark for. A path a folder above it pins gets an exception: the
    /// folder stays pinned, and the path and what is under it are not kept. A folder is
    /// let go whole: a pin or an exception below it comes off. Every path is checked
    /// before any mark changes.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub async fn unpin(&self, paths: &[PathBuf]) -> Result<u32, SyncError> {
        self.check_pinnable(paths).await?;
        self.set_pins(paths, false).await
    }

    /// Makes a pin hold for each path, or not (`ItemFilesInterface::set_pins`); how many paths a
    /// mark changed for. `PinnedCount` and `PinnedBytes` follow with the store's job
    /// (`status::store_totals`).
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(super) async fn set_pins(&self, paths: &[PathBuf], pinned: bool) -> Result<u32, SyncError> {
        Ok(self.require_mount()?.files_interface().set_pins(paths, pinned).await?)
    }
}

#[cfg(test)]
mod tests;
