//! How the daemon's memory goes back to the system after a burst of transfers (#404), and what
//! bounds it.
//!
//! **What bounds it.** An account's transfers run in the slots of its transfer pool, and each
//! holds about 1 MiB: an upload's part goes as a stream from the file, read
//! [`UploadPart::READ`](k1drive_cloud::UploadPart::READ) at a time, and its hash reads 1 MiB at a
//! time (`HASHED_AT_ONCE`). At most four hashes of a local content run at once
//! (`HASHES_AT_ONCE`). One transfer holds more, outside the slots: a restore of a Google Drive
//! revision holds each part whole, up to 10 MiB, and an account runs one restore at a time
//! (`FileCalls::restore_turn`). Its peak is not measured.
//!
//! **State owned:** none: one setting of glibc's allocator, made as the program starts.
//!
//! **Answers for:** an allocation of [`MAPPED_FROM`] bytes or more being mapped of its own, and
//! so given back to the system as soon as it is freed. glibc's own threshold moves up after such
//! allocations are freed, to 32 MiB at most, and from then on keeps them in its arenas, one per
//! thread that allocated, which it does not give back: after 32 uploads of 50 MiB at once the
//! daemon held 60 MiB in idle with it; without it, 44 MiB at the peak and 29 MiB in idle after. A
//! fixed threshold also turns that moving one off. Measured against jemalloc too, which held
//! 41 MiB in idle, and more at the peak.
//!
//! **Tested without the rest:**
// test: glibc_takes_the_threshold_of_mapped_allocations

/// The size from which an allocation is mapped of its own: under the 256 KiB a part of an upload
/// is read in (`k1drive_cloud::UploadPart::READ`), so that each read is one.
pub const MAPPED_FROM: usize = 128 * 1024;

/// Sets glibc's threshold of mapped allocations to [`MAPPED_FROM`]: whether glibc took it.
/// Called first by `main`, before the runtime and its threads start.
pub fn map_large_allocations() -> bool {
    // SAFETY: `mallopt` sets one parameter of glibc's allocator, under its own lock; it takes no pointer.
    unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, MAPPED_FROM as libc::c_int) == 1 }
}

#[cfg(test)]
mod tests;
