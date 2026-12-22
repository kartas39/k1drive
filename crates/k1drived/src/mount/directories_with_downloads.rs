//! Which directories of the folder have a file being downloaded below them, at any depth:
//! what a folder's state attribute says `hydrating` by.
//!
//! **State owned:** per directory, how many downloads run below it. Changed by the
//! downloader alone, through the guard one download holds ([`DownloadGuard`]): its
//! directories are counted when it begins and taken off when it is dropped — the
//! download's end, or the abort of its task. A directory whose count turned to or from 0
//! is announced (`EmblemAnnouncer::announce_items`), so that whoever watches the folder
//! reads its state again. No I/O but the announcement.
//!
//! **Which directories:** those above the file when its download began, as the rows said
//! then; a file moved while it is downloaded leaves the count where it began, until the
//! download ends.
//!
//! **Answers for:** the mount's answer to the state of a directory
//! ([`is_downloading_below`](DirectoriesWithDownloads::is_downloading_below)).
//!
//! **Tested without the rest:**
// test: a_directory_has_a_download_below_while_one_of_its_downloads_is_held
// test: only_the_directories_whose_count_turned_to_or_from_0_are_announced

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use k1drive_tree::LocalItemId;

use super::emblem_announcer::EmblemAnnouncer;

/// The directories with a download below them, of one mount.
pub(crate) struct DirectoriesWithDownloads {
    counts: Mutex<HashMap<LocalItemId, usize>>,
    /// Who is told of a directory whose count turned to or from 0.
    emblem_announcer: Arc<EmblemAnnouncer>,
}

impl DirectoriesWithDownloads {
    /// None yet. Made by the mount's build.
    pub(super) fn new(emblem_announcer: Arc<EmblemAnnouncer>) -> Self {
        Self { counts: Mutex::default(), emblem_announcer }
    }

    /// Whether a download runs below `directory`. Called for the state attribute of a
    /// directory.
    pub(super) fn is_downloading_below(&self, directory: LocalItemId) -> bool {
        crate::panic::lock(&self.counts).contains_key(&directory)
    }

    /// One more download runs below each of `directories`, until the guard it answers is
    /// dropped. Called by the download, once it knows the place of its file.
    pub(super) fn begin(self: &Arc<Self>, directories: Vec<LocalItemId>) -> DownloadGuard {
        let turned: Vec<LocalItemId> = {
            let mut counts = crate::panic::lock(&self.counts);
            directories
                .iter()
                .copied()
                .filter(|directory| {
                    let count = counts.entry(*directory).or_default();
                    *count += 1;
                    *count == 1
                })
                .collect()
        };
        self.emblem_announcer.announce_items(turned);
        DownloadGuard { owner: Arc::clone(self), directories }
    }
}

/// One download, counted below its directories while it is held.
pub(super) struct DownloadGuard {
    owner: Arc<DirectoriesWithDownloads>,
    directories: Vec<LocalItemId>,
}

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        let turned: Vec<LocalItemId> = {
            let mut counts = crate::panic::lock(&self.owner.counts);
            self.directories
                .iter()
                .copied()
                .filter(|directory| match counts.get_mut(directory) {
                    Some(count) if *count > 1 => {
                        *count -= 1;
                        false
                    }
                    Some(_) => counts.remove(directory).is_some(),
                    None => false,
                })
                .collect()
        };
        self.owner.emblem_announcer.announce_items(turned);
    }
}

#[cfg(test)]
mod tests;
