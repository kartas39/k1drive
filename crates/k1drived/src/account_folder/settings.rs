//! The account's own settings, kept in its section of `config.toml` and taken at once:
//! thumbnails, the user's pause, the ignore list, and the name conflict copies are made
//! with.

use std::sync::Arc;

use super::{SyncError, SyncService};
use crate::conditions::running::Settings;
use crate::local::IgnoreList;
use crate::status::snapshot::FolderSettings;

/// What is published of `run` and `ignore` (`Folder.Thumbnails`, `FreeSpaceReserve`,
/// `IgnorePatterns`).
pub(super) fn folder_settings(run: &Settings, ignore: &IgnoreList) -> FolderSettings {
    FolderSettings { thumbnails: run.thumbnails, free_space_reserve_gb: run.free_space_reserve_gb, ignore_patterns: ignore.patterns().to_vec() }
}

impl SyncService {
    /// Publishes the settings as they are taken now (`Folder.Thumbnails`, `FreeSpaceReserve`,
    /// `IgnorePatterns`; `docs/design/writes.md` §3 for the ignore list): every change of them
    /// is shown by this.
    fn publish_settings(&self) {
        // Read under the state's own lock: of two changes at once, the one published last
        // read last, so what is published is what is taken.
        self.state.update_if_changed(|s| s.settings = folder_settings(&self.running.settings(), &crate::panic::read(&self.ignore)));
    }

    /// `SetThumbnails`, `SetFreeSpaceReserve`, `Pause`, `Resume`: `change` is written to the account's section of
    /// `config.toml`, and taken at once. Refused `Unsupported` for a folder not connected to
    /// the cloud. Nothing here needs the account's sync to be running.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(crate) async fn change_run_settings(&self, change: impl FnOnce(&mut Settings) + Send + 'static) -> Result<(), SyncError> {
        self.require_record()?;
        // `config.toml` first, and the settings in memory only once it is written: a change
        // that is refused changes nothing, here or on the bus. One change at a time
        // ([`Running::changing`]), so two calls at once leave the file and memory the same.
        // Only what changed is written.
        let (running, section) = (Arc::clone(&self.running), self.wiring.account_section.clone());
        crate::task_start::blocking(move || {
            let _one = running.changing();
            let before = running.settings();
            let mut after = before;
            change(&mut after);
            section.save_run_settings(&before, &after)?;
            running.change(|s| *s = after);
            Ok::<_, SyncError>(())
        })
        .await
        .map_err(|e| SyncError::Io(format!("the settings task failed: {e}")))??;
        self.publish_settings();
        self.show_pause();
        Ok(())
    }

    /// `SetFreeSpaceReserve(gigabytes)`: how much of the free space of this computer's disk
    /// the downloads of pinned files leave from now on, written to `config.toml`. The
    /// plan of a running sync is woken: downloads that waited for space may start, and
    /// ones not started yet may wait.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(crate) async fn set_free_space_reserve(&self, gigabytes: u64) -> Result<(), SyncError> {
        self.change_run_settings(move |s| s.free_space_reserve_gb = gigabytes).await?;
        if let Some(parts) = self.view().parts {
            parts.sync_plan_wake.wake(crate::sync_parts::sync_plan_wake::WakeCause::SendingHoldChanged);
        }
        Ok(())
    }

    /// `SetIgnorePatterns(patterns)`: the account's ignore list from now on,
    /// written to `config.toml`: the folder's mount goes by it for every change made from
    /// now on. Refused `InvalidArgs` for a pattern that
    /// cannot match a name ([`IgnoreList::invalid`]).
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(crate) async fn set_ignore_patterns(&self, patterns: Vec<String>) -> Result<(), SyncError> {
        if let Some((pattern, why)) = patterns.iter().find_map(|p| IgnoreList::invalid(p).map(|why| (p, why))) {
            return Err(SyncError::InvalidArgs(format!("{pattern:?}: {why}")));
        }
        let mut unique: Vec<String> = Vec::new();
        for pattern in patterns {
            if !unique.contains(&pattern) {
                unique.push(pattern);
            }
        }
        // `config.toml` and the list the mount reads change together, under the
        // list's own lock: two calls at once leave both the same (the upload queue on the bus).
        let (shared, section) = (Arc::clone(&self.ignore), self.wiring.account_section.clone());
        crate::task_start::blocking(move || {
            let mut list = crate::panic::write(&shared);
            section.save_ignore_list(unique.clone())?;
            *list = IgnoreList::new(unique);
            Ok::<(), SyncError>(())
        })
        .await
        .map_err(|e| SyncError::Io(format!("the settings task failed: {e}")))??;
        self.publish_settings();
        // A folder whose mount is served, running or stopped, has its rows gone over once and its plan woken:
        // the list holds for what was made before it changed too.
        if let Some(parts) = self.view().parts {
            if let Err(error) = crate::sync_tasks::access_mode_change::apply_ignore_list_change(&parts.mount, &parts.sync_plan_wake).await {
                tracing::warn!("the changed ignore list was not applied to what the folder holds: {error}");
            }
        }
        Ok(())
    }

    /// `MachineName`: what a conflict copy is named after (`docs/design/writes.md` §5):
    /// `machine_name` in `config.toml`, or the host's name.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(crate) fn machine_name(&self) -> String {
        self.wiring.account_section.read_machine_name()
    }
}
