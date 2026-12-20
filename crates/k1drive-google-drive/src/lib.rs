//! Google Drive: everything that talks to the Drive API v3, and Google's sign-in values.
//!
//! What the crate offers, by module:
//!
//! - Google's sign-in values, in [`sign_in`]: where an app registration signs in, the scopes
//!   of each access mode, the host of the redirect. The sign-in itself is `k1drive-oauth`'s.
//! - The Drive API, in [`drive_api`]: [`drive_api::DriveApiClient`], its files, changes and
//!   uploads, and how a request failed.
//! - MD5, Google Drive's hash of a content, in [`md5_hasher`].
//! - The drive as a cloud drive, in [`cloud_drive`]: [`GoogleDrive`], `k1drive_cloud`'s
//!   `CloudDrive`, with its full listing of My Drive and its web links.
//!
//! The account's transfer pool and whether the service answers are `k1drive-cloud`'s; the
//! client reports into them.
//!
//! **Drive v3 over `reqwest`, not `google-drive3`.** The generated client of `google-apis-rs`
//! brings its own `hyper` client, outside `k1drive-proxy`, so the account's proxy, the pool and the
//! reachability would not reach its requests. Its upload is one call that runs the whole loop of
//! parts inside it: the session could not be kept across a restart, read for its progress, nor the
//! item read before the last part; nor are its downloads the ranges the mount asks. And it would
//! stand for only part of `drive_api`: the token's renewal, the waits of the rate limits, the
//! paging and the answers' errors would stay here.

pub mod cloud_drive;
pub mod drive_api;
pub mod md5_hasher;
pub mod sign_in;

pub use cloud_drive::GoogleDrive;

/// `mutex`, locked; also after a holder of it panicked. What is done under a lock of this
/// crate is one assignment or one reading, so the data is whole either way.
pub(crate) fn lock<T: ?Sized>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
