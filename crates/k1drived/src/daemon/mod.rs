//! The accounts of one daemon: the manager at `/io/github/kartas39/K1Drive/Accounts` —
//! `io.github.kartas39.K1Drive.Accounts`, `io.github.kartas39.K1Drive.Files` and the `ObjectManager` — and, for each
//! account, its `Account`, its folder's interfaces (`Folder`, `Transfers`, `UploadQueue`,
//! `Conflicts`, `LocalScan`, `ActivityLog`) and `TokenExport` at `/io/github/kartas39/K1Drive/Accounts/<id>`,
//! and each of its SharePoint libraries with a folder's interfaces below it (§3.4).
//!
//! [`startup::start`] is the daemon's startup, and says its order.
//!
//! Each account has its own mount, store, transfer pool, listing and plan's task, so a fault in
//! one account takes down only its own folder.

pub mod allocator;
pub mod build_version;
pub mod manager;
pub mod release_check;
pub mod startup;
pub mod stop;

