//! What the steps towards the cloud ask it through: the folder's drives, and the account's
//! transfer pool (`k1drive_cloud::transfer_pool`), which bounds what is in flight.
//!
//! **State owned:** none; the pool is the account's.
//!
//! **Whoever holds a slot of the pool waits for no other.** An upload that did waited for
//! itself once the pool had one slot, and for the others once each slot was held by one like it
//! (#495). So the pool is private here, a slot is never handed out, and there are two ways to one:
//! - [`CloudAccess::ask`], around one request that sends no content;
//! - [`CloudAccess::run_transfer`], around one file's content going up. What runs there is made
//!   with a [`DriveAccess`], which has no pool: a refusal that needs another look at the cloud ends
//!   the transfer, and the look is taken after it, by who has the `CloudAccess`.
//!
//! **Tested without the rest** by the parts that ask:
// test: a_step_that_sends_no_content_holds_a_metadata_slot_for_its_request
// test: the_upload_slot_is_held_from_the_first_request_to_the_end
// test: an_upload_that_reads_the_cloud_after_a_refusal_holds_no_slot_then
// test: uploads_refused_in_every_slot_of_the_pool_all_end

use std::future::Future;
use std::ops::Deref;
use std::sync::Arc;

use k1drive_cloud::transfer_pool::{Class, Size, TransferPool};
use k1drive_cloud::CloudDrive;
use k1drive_tree::{CloudItemReference, DriveId, StepMemory, Store, TreeError};

use super::fail_store;
use crate::cloud_drives::CloudDrives;
use crate::sync_parts::cloud_space::CloudSpace;
use crate::sync_parts::step_outcome::{StepOutcome, StepRefusal};

/// The folder's drives, with its store and clock, and no slot of the pool to wait for.
#[derive(Clone)]
pub(crate) struct DriveAccess {
    /// The folder's drives: a request about an item goes to the drive of its reference
    /// (`drive_of`), what names no item to the account's own.
    pub(crate) drives: CloudDrives,
    /// The account's own drive: what an answer's item and parent are referenced in when the
    /// answer names it in any spelling. A step whose reference names a drive neither this nor
    /// one the folder opened is answered `StepFailure::AnswerUnreadable`, and nothing is sent.
    pub(crate) drive_id: DriveId,
    pub(crate) store: Store,
    /// Unix seconds: the account's clock, which the tests hold.
    pub(crate) clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl DriveAccess {
    /// The drive a request about the item `reference` names goes to.
    pub(crate) fn drive_of(&self, reference: &CloudItemReference) -> Arc<dyn CloudDrive> {
        self.drives.of(&reference.drive_id)
    }

    /// The account's own drive: the questions that name no item (its quota).
    pub(crate) fn own_drive(&self) -> &Arc<dyn CloudDrive> {
        self.drives.own()
    }

    /// What a `NoSpace` of a request into the drive `drive_id`, for content of `size` bytes,
    /// answers: in the account's own drive, what `cloud_space` reads of its quota
    /// (`CloudSpace::refuse_for_space`); in another — a folder shared with the account —,
    /// `StepRefusal::OwnerFull`, with no read: the owner's quota is not the account's.
    pub(crate) async fn refuse_for_space(&self, cloud_space: &CloudSpace, drive_id: &DriveId, size: u64) -> StepRefusal {
        if *drive_id != self.drive_id {
            return StepRefusal::OwnerFull;
        }
        cloud_space.refuse_for_space(self.own_drive().as_ref(), size, (self.clock)()).await
    }

    /// Whether the steps send requests about an item of the drive `id`: the account's own, or one
    /// the folder opened.
    pub(crate) fn is_reached(&self, id: &DriveId) -> bool {
        *id == self.drive_id || self.drives.is_opened(id)
    }

    /// One job of the store's writer about the step memory, a failure of it the step's.
    pub(super) async fn write_step_memory<T: Send + 'static>(&self, write: impl FnOnce(&mut StepMemory<'_>) -> Result<T, TreeError> + Send + 'static) -> Result<T, StepOutcome> {
        self.store.call(move |store| write(&mut store.step_memory())).await.map_err(fail_store)
    }
}

/// What every part that asks the cloud is made with: the drives, and the two ways to a slot of
/// the account's pool (the module's doc).
#[derive(Clone)]
pub(crate) struct CloudAccess {
    drive_access: DriveAccess,
    /// Never handed out.
    pool: Arc<TransferPool>,
}

impl Deref for CloudAccess {
    type Target = DriveAccess;

    fn deref(&self) -> &DriveAccess {
        &self.drive_access
    }
}

impl CloudAccess {
    pub(crate) fn new(drive_access: DriveAccess, pool: Arc<TransferPool>) -> Self {
        Self { drive_access, pool }
    }

    /// The drives alone, for what runs in a transfer.
    pub(super) fn drive_access(&self) -> &DriveAccess {
        &self.drive_access
    }

    /// `request` sent with a slot of `Class::Metadata`, let go with its answer. It begins once
    /// the slot is there, and asks for none itself.
    pub(super) async fn ask<T>(&self, request: impl Future<Output = T>) -> T {
        let _slot = self.pool.acquire(Class::Metadata).await;
        request.await
    }

    /// `sending`, the upload of a content of `size` bytes, run with a slot of `Class::Upload`:
    /// it begins once the slot is there, and the slot is let go with its end, as a success of the
    /// pool for `Ok` alone.
    pub(super) async fn run_transfer<T, E>(&self, size: u64, sending: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        let mut slot = self.pool.acquire_sized(Class::Upload, Size::of(size)).await;
        let ended = sending.await;
        if ended.is_ok() {
            slot.succeeded();
        }
        ended
    }

    /// The pool, for what a test asks of it.
    #[cfg(test)]
    pub(super) fn pool(&self) -> &Arc<TransferPool> {
        &self.pool
    }
}
