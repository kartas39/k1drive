//! The states of the folders shared with the account that it has shortcuts to:
//! per cloud file system, the person's access as last read (hourly; at each listing of a folder that a
//! read-write account may only view, as its person was told to ask the owner for more), of a SharePoint
//! library or a folder in one why it takes no changes, and the trouble its last listing met;
//! the account's consent to reach all files, and whether it is read-write; and the folders whose
//! access changed since the plan's task last announced them.
//!
//! **State owned:** those, in memory: a start of the sync reads every access again, and each
//! listing says its trouble again. What SharePoint last answered of a library is in the rows too
//! (`CloudFileSystem::library_rule`), and is taken from them as the folder is first followed: with
//! no answer the library is not written to, and a start with no network has none. Times are of the
//! account's clock, which it is made with.
//! Changed by the listing of each shared folder (`set_access`, `take_library_rule`, `set_trouble`,
//! `follow` for those the rows have), by the account's watcher and the folder's start
//! (`set_account`), and by a
//! refresh or a step refused `Forbidden` (`ask_access_again`). The plan's task takes the folders
//! whose access changed (`take_access_changes`) and announces the marks of their directories:
//! Dolphin reads `user.k1drive.shared` again.
//!
//! **Answers for:** what holds what is sent into a shared folder ([`decide_shared_folder_hold`]),
//! what a refused read of one says of it ([`decide_shared_folder_trouble`]), whether the items in it
//! take changes ([`is_shared_folder_writable`]), when its access is read again ([`is_access_due`]),
//! and what the bus says of it ([`decide_shared_folder_state`]). The first listing that has not
//! ended is no state of here: the store says it (a file system with no change cursor), and the
//! plan's reading adds its hold.
//!
//! **Tested without the rest**, a test per case of each decision:
// test: a_refused_read_of_a_shared_folder_is_its_trouble_and_any_other_failure_none
// test: a_trouble_holds_before_the_access
// test: a_refused_folder_is_not_granted_while_the_account_has_not_given_its_consent
// test: a_folder_to_view_only_and_one_whose_changes_are_not_listed_take_no_change
// test: the_access_is_read_at_the_first_listing_when_asked_again_and_hourly
// test: a_folder_to_view_only_is_asked_at_every_listing_of_a_read_write_account
// test: a_switch_of_the_mode_lists_a_folder_to_view_only_again
// test: a_persons_folder_that_may_only_be_read_takes_no_change_until_the_consent_is_given
// test: the_states_hold_each_shared_folder_and_forget_one_the_rows_do_not_have
// test: a_shared_folder_is_said_by_its_trouble_the_consent_and_its_access
// test: a_library_takes_changes_only_while_its_rule_says_so
// test: a_library_is_followed_with_the_rule_the_rows_keep_and_then_by_its_own_readings

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use k1drive_cloud::{decide_library_rule_after, CloudError, DriveKind, ItemAccess, ItemShare, LibraryReadOnly, LibraryRuleRead};
use k1drive_tree::{CloudFileSystemId, CloudFileSystems, SharedFolderHold};

use crate::account::all_files_consent::AllFilesConsent;

/// How long an access read is taken as it is.
pub(crate) const ACCESS_READ_EVERY_SECONDS: i64 = 3600;

/// What a refused read of a shared folder says of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SharedFolderTrouble {
    /// The shared folder answered `403` or `404`: the owner stopped sharing it or deleted it,
    /// or the token of a work or school account may not reach files shared with it.
    FolderRefused,
    /// The owner's drive does not list a folder's changes. It is not walked by `/children`
    /// instead: that is a request per directory each cycle, thousands on a large library, and a
    /// second way to list for a rare drive (limitations log F314).
    ChangesNotListed,
}

/// The person's access to a shared folder and its owner's name, and when they were read (Unix
/// seconds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AccessReading {
    pub(crate) access: ItemAccess,
    pub(crate) owner: Option<String>,
    pub(crate) read_at: i64,
}

/// What is known of one shared folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct KnownSharedFolder {
    /// `None` until read in this run; never read of a library, whose rule has the person's rights.
    pub(crate) access: Option<AccessReading>,
    /// It is a SharePoint library, or a folder in one, as the rows say: `library_rule` is of it.
    pub(crate) is_library: bool,
    /// Why the library takes no changes; `None` where it takes them, and of any other folder.
    pub(crate) library_rule: Option<LibraryReadOnly>,
    /// Why the last reading of the rule failed: each failure is logged once.
    library_rule_failure: Option<String>,
    /// Why the cloud did not list it when last asked; `None` once it gave a page of it. A failure
    /// of another kind leaves it.
    pub(crate) trouble: Option<SharedFolderTrouble>,
    /// A refresh or a refused step asked for its access to be read again.
    pub(crate) is_access_asked: bool,
}

/// The trouble `error`, the answer to a read of a shared folder's changes or rights, says;
/// `None` for a failure of any other kind, which the listing tries again as any. Pure.
pub(crate) fn decide_shared_folder_trouble(error: &CloudError) -> Option<SharedFolderTrouble> {
    match error {
        CloudError::Forbidden | CloudError::NotFound => Some(SharedFolderTrouble::FolderRefused),
        CloudError::Unsupported => Some(SharedFolderTrouble::ChangesNotListed),
        _ => None,
    }
}

/// What the bus says of a shared folder (`Folder.SharedFolders`): it syncs, or what keeps it from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SharedFolderState {
    Syncing,
    /// The owner stopped sharing it or deleted it.
    Unreachable,
    /// A work or school account must allow access to all files.
    NotGranted,
    /// The person's access to the library was taken away, or it was deleted.
    LibraryUnreachable,
    /// The owner's drive does not list its changes.
    ChangesNotListed,
    /// It takes no changes, though the account is read-write: a library by its rule, a person's
    /// folder as one to view only or one K1Drive was not allowed to change.
    ReadOnly(LibraryReadOnly),
}

impl SharedFolderState {
    /// Its word on the bus.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            SharedFolderState::Syncing => "syncing",
            SharedFolderState::Unreachable => "unreachable",
            SharedFolderState::NotGranted => "not-granted",
            SharedFolderState::LibraryUnreachable => "library-unreachable",
            SharedFolderState::ChangesNotListed => "changes-not-listed",
            SharedFolderState::ReadOnly(rule) => rule.as_str(),
        }
    }
}

/// What the bus says of a shared folder in `state`, the account's consent being `consent`: its
/// trouble, as [`decide_shared_folder_hold`] reads it, else why it takes no changes, which
/// nobody misses in an account that is read-only itself, else that it syncs. Pure.
pub(crate) fn decide_shared_folder_state(state: &KnownSharedFolder, consent: AllFilesConsent, is_read_write: bool) -> SharedFolderState {
    match state.trouble {
        Some(SharedFolderTrouble::FolderRefused) if consent == AllFilesConsent::NotGiven => SharedFolderState::NotGranted,
        Some(SharedFolderTrouble::FolderRefused) if state.is_library => SharedFolderState::LibraryUnreachable,
        Some(SharedFolderTrouble::FolderRefused) => SharedFolderState::Unreachable,
        Some(SharedFolderTrouble::ChangesNotListed) => SharedFolderState::ChangesNotListed,
        None => find_what_keeps_changes_out(state, consent).filter(|_| is_read_write).map_or(SharedFolderState::Syncing, SharedFolderState::ReadOnly),
    }
}

/// Why a shared folder in `state` that is read takes no changes, the account's consent being
/// `consent`: a library's own rule; of a person's folder, that it is to view only, or that the
/// account may read all files and change its own alone, which Microsoft's description of
/// `Files.ReadWrite` says of every folder in another person's drive (measured on a library that is
/// not the person's own, 2026-12-28, not on another person's folder). Pure.
fn find_what_keeps_changes_out(state: &KnownSharedFolder, consent: AllFilesConsent) -> Option<LibraryReadOnly> {
    if state.is_library {
        return state.library_rule;
    }
    match state.access.as_ref()?.access {
        ItemAccess::Read => Some(LibraryReadOnly::ViewOnly),
        ItemAccess::Write => (consent == AllFilesConsent::GivenToRead).then_some(LibraryReadOnly::WritesNotGranted),
        ItemAccess::Unknown => None,
    }
}

/// The access to a shared folder in `state` that is shown; `None` until read. A library's follows
/// from its rule: whatever keeps changes out of it, nothing in it can be changed here; unknown while
/// it was not checked, or K1Drive was not allowed to write, which hides what the person may do. Pure.
pub(crate) fn decide_shown_access(state: &KnownSharedFolder) -> Option<ItemAccess> {
    match state.library_rule {
        _ if !state.is_library => state.access.as_ref().map(|reading| reading.access),
        Some(LibraryReadOnly::NotChecked | LibraryReadOnly::WritesNotGranted) => None,
        Some(_) => Some(ItemAccess::Read),
        None => Some(ItemAccess::Write),
    }
}

/// What holds what is sent into a shared folder in `state`, the account's consent being `consent`;
/// `None` when nothing does. A trouble first: a refused folder is `NotGranted` while the account
/// has not given its consent to reach all files, and `Unreachable` otherwise; then one
/// K1Drive was not allowed to change, which the same consent ends; then a folder to
/// view only, and a library that takes no changes. Pure.
pub(crate) fn decide_shared_folder_hold(state: &KnownSharedFolder, consent: AllFilesConsent) -> Option<SharedFolderHold> {
    match state.trouble {
        Some(SharedFolderTrouble::FolderRefused) if consent == AllFilesConsent::NotGiven => Some(SharedFolderHold::NotGranted),
        Some(SharedFolderTrouble::FolderRefused) => Some(SharedFolderHold::Unreachable),
        Some(SharedFolderTrouble::ChangesNotListed) => Some(SharedFolderHold::ChangesNotListed),
        None => find_what_keeps_changes_out(state, consent).map(|reason| match reason {
            LibraryReadOnly::WritesNotGranted => SharedFolderHold::NotGranted,
            _ => SharedFolderHold::ReadOnly,
        }),
    }
}

/// Whether the items in a shared folder in `state` take changes, the account's consent being
/// `consent`: not in a folder shared to view only, nor in one K1Drive was not allowed to change, nor
/// in one whose changes are not listed, where a file written would meet names it
/// cannot see, nor in a library that takes none or was not asked yet. An access not known is taken as `Write`: the cloud's `403` then answers, and a
/// change is kept and waits, rather than refused by what was true before the start. Pure.
pub(crate) fn is_shared_folder_writable(state: &KnownSharedFolder, consent: AllFilesConsent) -> bool {
    state.trouble != Some(SharedFolderTrouble::ChangesNotListed) && find_what_keeps_changes_out(state, consent).is_none()
}

/// Whether the access to a shared folder in `state` is read before its listing at `now`: never read
/// in this run, asked for again, or read [`ACCESS_READ_EVERY_SECONDS`] ago. In an account that
/// `is_read_write` a folder to view only is asked at every listing, as a library is: the person was
/// told to ask its owner for more, and waits for it. Pure.
pub(crate) fn is_access_due(state: &KnownSharedFolder, is_read_write: bool, now: i64) -> bool {
    match &state.access {
        None => true,
        Some(_) if state.is_access_asked => true,
        Some(reading) if is_read_write && reading.access == ItemAccess::Read => true,
        Some(reading) => now - reading.read_at >= ACCESS_READ_EVERY_SECONDS,
    }
}

/// The states of the folders shared with one account.
pub(crate) struct SharedFolderStates {
    inner: Mutex<Inner>,
    /// Unix seconds: the account's clock.
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

#[derive(Debug, Default)]
struct Inner {
    shared_folders: BTreeMap<CloudFileSystemId, KnownSharedFolder>,
    consent: AllFilesConsent,
    /// The account's folder takes changes: the rules of its libraries matter.
    is_read_write: bool,
    /// Those whose access, as the mount answers it, changed since the last `take_access_changes`.
    access_changed: BTreeSet<CloudFileSystemId>,
}

impl Inner {
    /// The shared folders whose items take no change ([`is_shared_folder_writable`]).
    fn list_unwritable(&self) -> BTreeSet<CloudFileSystemId> {
        self.shared_folders.iter().filter(|(_, state)| !is_shared_folder_writable(state, self.consent)).map(|(&shared, _)| shared).collect()
    }
}

impl SharedFolderStates {
    /// Made by the folder's first start, before the mount: kept with the mount.
    pub(crate) fn new(clock: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        Self { inner: Mutex::default(), clock }
    }

    /// What is known of `shared`: nothing yet for one no listing ran for.
    pub(crate) fn find(&self, shared: CloudFileSystemId) -> KnownSharedFolder {
        crate::panic::lock(&self.inner).shared_folders.get(&shared).cloned().unwrap_or_default()
    }

    /// Whether the access to `shared` is read before its listing now ([`is_access_due`]).
    pub(crate) fn is_access_due(&self, shared: CloudFileSystemId) -> bool {
        let is_read_write = crate::panic::lock(&self.inner).is_read_write;
        is_access_due(&self.find(shared), is_read_write, (self.clock)())
    }

    /// The access to `shared` was read now, as `share`: it is not asked for again until it is
    /// due.
    pub(crate) fn set_access(&self, shared: CloudFileSystemId, share: ItemShare) {
        let read_at = (self.clock)();
        let mut inner = crate::panic::lock(&self.inner);
        let state = inner.shared_folders.entry(shared).or_default();
        // The mount answers `unknown` until the access is read: a first read of it is no change.
        let was = state.access.as_ref().map_or(ItemAccess::Unknown, |reading| reading.access);
        let is_changed = was != share.access;
        state.access = Some(AccessReading { access: share.access, owner: share.owner, read_at });
        state.is_access_asked = false;
        if is_changed {
            inner.access_changed.insert(shared);
        }
    }

    /// Whether the rule of `shared` is asked before its listing: of a library, while the account is
    /// read-write.
    pub(crate) fn wants_library_rule(&self, shared: CloudFileSystemId) -> bool {
        let inner = crate::panic::lock(&self.inner);
        inner.is_read_write && inner.shared_folders.get(&shared).is_some_and(|state| state.is_library)
    }

    /// The rule of the library `shared` was asked, and `read` came. A failure is logged when it is
    /// not the one before; it names no site.
    pub(crate) fn take_library_rule(&self, shared: CloudFileSystemId, read: &LibraryRuleRead) {
        let mut inner = crate::panic::lock(&self.inner);
        let state = inner.shared_folders.entry(shared).or_default();
        let failure = read.as_ref().err().map(ToString::to_string);
        if let Some(failure) = failure.as_ref().filter(|failure| state.library_rule_failure.as_ref() != Some(*failure)) {
            tracing::warn!("whether the library of the shared folder {shared} takes changes could not be read: {failure}");
        }
        state.library_rule_failure = failure;
        let (rule, access) = (state.library_rule, decide_shown_access(state));
        state.library_rule = decide_library_rule_after(rule, read);
        if state.library_rule != rule {
            tracing::info!("the library of the shared folder {shared} takes changes: {}", state.library_rule.map_or("yes", LibraryReadOnly::as_str));
        }
        if decide_shown_access(state) != access {
            inner.access_changed.insert(shared);
        }
    }

    /// The shared folders whose access changed since the last call, taken: the plan's task
    /// announces the marks of their directories after its round.
    pub(crate) fn take_access_changes(&self) -> Vec<CloudFileSystemId> {
        std::mem::take(&mut crate::panic::lock(&self.inner).access_changed).into_iter().collect()
    }

    /// What the cloud said of the listing of `shared` last: a page, or why not.
    pub(crate) fn set_trouble(&self, shared: CloudFileSystemId, trouble: Option<SharedFolderTrouble>) {
        crate::panic::lock(&self.inner).shared_folders.entry(shared).or_default().trouble = trouble;
    }

    /// Every access is read again at the folder's next listing: a refresh, or a step refused
    /// `Forbidden`.
    pub(crate) fn ask_access_again(&self) {
        for state in crate::panic::lock(&self.inner).shared_folders.values_mut() {
            state.is_access_asked = true;
        }
    }

    /// The rows have `file_systems`: every other shared folder is forgotten, and one they say is a
    /// library, which was not known as one, has the rule they keep. Called by the folder's start,
    /// before anything asks whether an item takes changes, and by the listing.
    pub(crate) fn follow(&self, file_systems: &CloudFileSystems) {
        let mut inner = crate::panic::lock(&self.inner);
        inner.shared_folders.retain(|&shared, _| file_systems.find(shared).is_some());
        for library in file_systems.list_shared_folders().filter(|shared| shared.drive_kind == Some(DriveKind::SharePoint)) {
            let state = inner.shared_folders.entry(library.id).or_default();
            if !state.is_library {
                (state.is_library, state.library_rule) = (true, library.library_rule);
            }
        }
    }

    /// The account's consent to reach all files is `consent`, and its folder takes changes where it
    /// `is_read_write`; answers whether that asks for the shared folders to be listed now: the
    /// consent changed, or the mode, which says whether the rule of a library matters and whether a folder
    /// to view only is said to be one. A folder that takes changes by the
    /// new consent, or takes none, is announced as one whose access changed.
    pub(crate) fn set_account(&self, consent: AllFilesConsent, is_read_write: bool) -> bool {
        let mut inner = crate::panic::lock(&self.inner);
        let unwritable = inner.list_unwritable();
        let is_consent_changed = std::mem::replace(&mut inner.consent, consent) != consent;
        let turned: Vec<_> = inner.list_unwritable().symmetric_difference(&unwritable).copied().collect();
        inner.access_changed.extend(turned);
        let is_mode_changed = std::mem::replace(&mut inner.is_read_write, is_read_write) != is_read_write;
        let is_said_by_mode = |state: &KnownSharedFolder| state.is_library || decide_shown_access(state) == Some(ItemAccess::Read);
        is_consent_changed || (is_mode_changed && inner.shared_folders.values().any(is_said_by_mode))
    }

    /// What holds each shared folder a listing told of ([`decide_shared_folder_hold`]): the plan's
    /// `CallerFacts::shared_folder_holds`.
    pub(crate) fn list_holds(&self) -> BTreeMap<CloudFileSystemId, SharedFolderHold> {
        let inner = crate::panic::lock(&self.inner);
        inner.shared_folders.iter().filter_map(|(&shared, state)| Some((shared, decide_shared_folder_hold(state, inner.consent)?))).collect()
    }

    /// The access to `shared` as its directory's mark says it ([`decide_shown_access`]).
    pub(crate) fn find_shown_access(&self, shared: CloudFileSystemId) -> ItemAccess {
        decide_shown_access(&self.find(shared)).unwrap_or(ItemAccess::Unknown)
    }

    /// What the bus says of `shared`: its owner's name, which a library has none of, the access and
    /// the state ([`decide_shared_folder_state`]).
    pub(crate) fn describe(&self, shared: CloudFileSystemId) -> (Option<String>, Option<ItemAccess>, SharedFolderState) {
        let inner = crate::panic::lock(&self.inner);
        let state = inner.shared_folders.get(&shared).cloned().unwrap_or_default();
        let owner = state.access.as_ref().and_then(|reading| reading.owner.clone());
        (owner, decide_shown_access(&state), decide_shared_folder_state(&state, inner.consent, inner.is_read_write))
    }

    /// The shared folders whose items take no change ([`is_shared_folder_writable`]): the mount's.
    pub(crate) fn list_unwritable(&self) -> BTreeSet<CloudFileSystemId> {
        crate::panic::lock(&self.inner).list_unwritable()
    }
}

#[cfg(test)]
mod tests;
