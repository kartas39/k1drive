//! k1drived: the K1Drive user daemon, and where the code of every program is entered.
//!
//! K1Drive is a OneDrive and Google Drive client for Linux that works like Windows' Files
//! On-Demand. Each account's folder is a FUSE mount that `k1drived` serves as the user: every file
//! of the drive is there at its real name, size and time, and a file that is not on disk is fetched
//! when a program reads it. Each source file opens with a `//!` comment that says what it holds;
//! this one says where each thing is.
//!
//! # The programs and the crates
//!
//! - `k1drived`, this crate: the daemon, a systemd user service that D-Bus activation starts. It
//!   does the work of every account, and makes every connection to the network: the clients make
//!   none.
//! - `k1drivectl`: everything the window does, from the command line.
//! - `k1drive` (the crate `k1drive-window`): the window and its tray icon. It shows what the daemon
//!   publishes and calls its methods; it never touches the folder.
//! - The Dolphin plugins (`dolphin/`, C++): emblems drawn from the attributes the mount answers,
//!   and the entries of the context menu.
//!
//! The libraries, with who uses each:
//!
//! - [`k1drive_tree`], the daemon's: the store of one folder (the items and their versions, the
//!   pins, the conflicts) and the sync plan, a pure function of the rows.
//! - [`k1drive_cloud`], the daemon's: what the daemon asks of a cloud drive (`CloudDrive`), in the
//!   types of every service, and the account's transfer pool.
//! - [`k1drive_onedrive`] and [`k1drive_google_drive`], the daemon's: the two services, over
//!   Microsoft Graph and Google's Drive API v3, each with its sign-in values.
//! - [`k1drive_oauth`], the daemon's: the sign-in and the tokens, whatever the service.
//! - [`k1drive_proxy`], the daemon's: the proxy each connection goes through, and the HTTP clients.
//! - [`k1drive_fs`], the daemon's: the folder's files on disk, their extended attributes, the
//!   probe.
//! - [`k1drive_dbus`], of the daemon and every client: the bus's names, proxies and refusals, and
//!   the rules of an account's label and of an app registration.
//! - [`k1drive_logging`], of the daemon and the window: the log, one line an event.
//! - `k1drive-reason` and `k1drive-text`, of the tree and the clients: why a change waits, as a
//!   code, and the one catalogue of the sentences a client shows for a code.
//!
//! The contract between the daemon and its clients is `dbus/*.xml`.
//!
//! # The daemon's parts
//!
//! In the order of the layers (`CONTRIBUTING.md`, rule 3): a directory uses only those before it.
//!
//! - [`config`]: `config.toml`, its one owner, and the files' places.
//! - [`account`]: an account's sign-in, its tokens, its secrets and its mode.
//! - `folder`: the folder on disk: its registration and the names the daemon keeps for itself.
//! - [`conditions`]: the automatic hold's sources: a metered connection, the battery, the power.
//! - [`status`]: what is shown of a folder: its snapshot, its state as a whole, its trouble.
//! - `content_source`: where a file's content is read from: the cloud, as ranges or whole.
//! - `local`: the names that stay local, and the machine's name in a conflict copy's.
//! - `sync_parts`: what the tasks of one folder's sync share: the steps running, the holds.
//! - [`mount`]: the folder as a FUSE mount over the rows.
//! - `folder_steps` and `cloud_steps`: the runners of the plan's steps towards the folder and
//!   towards the cloud.
//! - `listing`: the cloud's changes into the rows, by its change feed and its push channel.
//! - [`desktop`]: thumbnails, Baloo and KDE's directory notifications.
//! - [`upload_queue`]: what the bus says of what waits and of what was left out.
//! - `sync_plan_task`: the loop that makes the plan and runs its steps.
//! - `sync_tasks`: a folder's sync as a whole: its tasks, their start and stop.
//! - [`account_folder`]: one account's folder, `SyncService`, made of its parts.
//! - [`daemon`]: the accounts of one daemon, its start and its stop.
//! - `sentences`: every sentence the daemon says to a person about what is wrong.
//! - [`dbus`]: the bus's interfaces, thin wrappers over the parts.
//!
//! Beside the layers: `clock`, [`cloud_service`], `cloud_drives`, [`panic`](mod@panic) and
//! [`task_start`].
//!
//! # One folder's threads and tasks
//!
//! - The mount's threads, four (`mount::item_mount`), answer every request of the kernel from the
//!   rows, each on a reading connection of its own, and wait for no listing. One case waits on
//!   the tree lock, indirectly: an open of a row that says "on disk" over no file waits for the
//!   write-operation thread to mend the row (`mount::item_kernel_requests`).
//! - The write-operation thread (`mount::write_operation_thread`) makes every change of the backing
//!   directory and its row, one job at a time under the tree lock: a program's changes, the steps
//!   towards the folder, landings, free-ups.
//! - The store's thread ([`k1drive_tree::Store`]) holds the one connection that writes.
//! - The listing poller (`listing::listing_poller`), with the push channel (`listing::live`),
//!   writes the cloud's changes into the rows. It takes no tree lock.
//! - The plan's task (`sync_plan_task`) reads what differs, makes the plan and runs its steps; the
//!   runtime's tasks fetch the ranges and downloads.
//! - The thumbnail filler (`desktop::thumbs`) writes the cloud's thumbnails into the freedesktop
//!   cache, where KIO finds them.
//! - The inotify bridge (`mount::item_inotify_bridge`) tells watchers of what changed in the
//!   folder by no program's request.
//!
//! # What holds across them
//!
//! 1. **What the folder shows is the rows.** Every name, place and attribute is the item's local
//!    version, never the disk's, the plan's or the cloud's, but for the four exceptions
//!    `mount::item_attributes` lists.
//! 2. **A program never reads bytes of the wrong content.** A file not on disk is read as ranges of
//!    the content it was opened as (`content_source`); a download lands only once its size and hash
//!    are checked (`mount::item_downloader`); a row says "on disk" only once the disk holds the
//!    file for good (`mount::item_download_landing`).
//! 3. **Local changes are never lost.** The first writer's open marks the content changed before a
//!    byte is written (`mount::item_write_operations`); a copy is freed only while it is synced and
//!    nobody writes it (`mount::item_free_up`); a file changed on both sides is kept twice (the
//!    plan's conflict copy, [`k1drive_tree::ConflictRow`]); a file missing from the disk at the
//!    start is not removed in the cloud (`mount::backing_directory_check`).
//! 4. **Every step is conditional.** A step runs outside the tree lock, and its commit writes only
//!    if the row still has the versions it was planned from ([`k1drive_tree::StepCommitOutcome`]):
//!    otherwise it changes nothing, and the next plan decides.
//! 5. **A crash loses nothing that costs the person.** A name change in the backing directory is on
//!    record before the disk is touched, and the check at the start finishes or undoes it
//!    ([`k1drive_tree::PlaceChangeRecord`], `mount::start_check`). A request that changes the cloud
//!    is on record before it leaves, and is settled at the start (`k1drive_tree`'s
//!    `step_memory`). A lost store costs one listing: a downloaded copy carries its cloud id,
//!    which the check at the start reads (`mount::backing_directory_check`).
//! 6. **Nothing runs as root.** The system's `fusermount3` is the only setuid program involved.

pub mod config;
pub mod account;
pub(crate) mod folder;
pub mod conditions;
pub mod status;
pub(crate) mod content_source;
pub(crate) mod local;
pub(crate) mod sync_parts;
pub mod mount;
pub(crate) mod folder_steps;
pub(crate) mod cloud_steps;
pub(crate) mod listing;
pub mod desktop;
pub(crate) mod sync_plan_task;
pub(crate) mod sync_tasks;
pub mod upload_queue;
pub mod account_folder;
pub mod daemon;
pub(crate) mod sentences;
pub mod dbus;

/// Not a layer: the wall clock, read in one place.
pub(crate) mod clock;

/// Not a layer: the cloud services built into the program, and the trait a sentence in a
/// service's words is said by, which every layer may name.
pub mod cloud_service;
/// Not a layer: the drives one folder sends requests to, which every layer that asks the cloud
/// names.
pub(crate) mod cloud_drives;

/// Not a layer: what a caught panic said, and a lock taken after one.
pub mod panic;
/// Not a layer: the start of a task or a thread, in the span of whoever starts it.
pub mod task_start;

/// A fake OneDrive on wiremock: the tests of every area that talks to OneDrive, and the VM
/// suite (`fault-injection`).
#[cfg(any(test, feature = "fault-injection"))]
#[path = "tests/fake_onedrive/mod.rs"]
pub mod fake_onedrive;

/// A fake Google Drive on wiremock: the tests of Google Drive's cases, and the VM suite
/// (`fault-injection`).
#[cfg(any(test, feature = "fault-injection"))]
#[path = "tests/fake_google_drive/mod.rs"]
pub mod fake_google_drive;
