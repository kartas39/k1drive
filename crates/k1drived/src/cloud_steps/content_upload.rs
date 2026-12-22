//! A file's content sent to the cloud, and what is made of a refusal of it: the transfer itself is
//! `content_transfer`'s, and what it ends with is followed here.
//!
//! **State owned:** none.
//!
//! **The pool's slot** is taken here, not by the plan's task, which only counts
//! (`step_choice::StepLimits`): `Class::Upload`, by the content's size, around the transfer and
//! nothing else (`CloudAccess::run_transfer`). What reads the cloud after a refusal
//! (`LostAnswers`) begins once that slot was let go, and takes a `Class::Metadata` slot of its own.
//!
//! **Tested without the rest**, against the fixture's fake OneDrive, and a session's whole
//! content gone on with against the fake Google Drive:
// test: an_empty_file_is_sent_by_one_request_and_opens_no_session
// test: an_opening_is_kept_before_the_request_and_the_session_before_its_first_byte
// test: an_opening_whose_request_was_answered_for_certain_is_settled_and_one_whose_answer_was_lost_stays
// test: a_session_of_the_same_content_is_gone_on_with_from_where_cloud_says_it_got
// test: a_session_whose_empty_file_is_elsewhere_is_gone_on_with_and_answers_that_place
// test: a_hold_between_two_parts_keeps_the_session
// test: a_full_cloud_between_two_parts_keeps_the_session
// test: a_file_changed_between_two_parts_abandons_the_session
// test: a_session_found_gone_whose_content_is_in_cloud_is_the_upload_that_went_through
// test: an_upload_answered_with_no_valid_size_is_committed_with_the_size_sent
// test: a_session_whose_last_part_went_in_is_the_upload_that_went_through
// test: a_part_sent_again_is_not_hashed_again
// test: a_session_found_gone_otherwise_is_forgotten_and_said
// test: an_answer_with_another_hash_for_a_new_file_is_remembered_and_its_removal_asked
// test: an_answer_with_another_hash_for_an_existing_item_keeps_the_fact_of_the_own_upload
// test: an_answer_with_another_hash_and_no_valid_size_keeps_no_fact_of_the_own_upload
// test: a_library_that_changes_what_it_is_sent_is_taken_as_newer_and_never_sent_again
// test: a_library_that_keeps_a_content_as_sent_agrees_with_the_folder
// test: a_changed_file_of_several_parts_goes_into_its_item
// test: a_rename_in_cloud_does_not_hold_back_the_content_sent_into_the_item
// test: a_change_of_the_content_in_cloud_during_the_session_refuses_its_last_part
// test: a_changed_item_that_holds_the_hash_sent_is_the_upload_that_went_through
// test: the_upload_slot_is_held_from_the_first_request_to_the_end
// test: an_upload_that_reads_the_cloud_after_a_refusal_holds_no_slot_then
// test: uploads_refused_in_every_slot_of_the_pool_all_end
// test: an_upload_found_in_cloud_after_a_refusal_is_no_success_of_the_pool
// test: a_session_gone_whose_empty_file_is_elsewhere_is_looked_for_at_that_place
// test: an_upload_begins_by_the_size_and_the_session_the_step_memory_still_says
// test: an_upload_stops_between_parts_for_a_hold_and_for_a_full_cloud
// test: a_new_file_is_sent_in_parts_through_one_session_and_marked_when_its_commit_is_written
// test: a_file_too_big_for_the_space_left_is_its_own_refusal
// test: a_part_refused_for_good_abandons_the_session_and_one_refused_for_now_keeps_it
// test: an_answer_with_another_hash_whose_item_is_removed_at_once_is_forgotten
// test: an_item_an_earlier_upload_left_is_removed_adopted_or_left_before_the_file_is_sent_again
// test: an_existing_item_that_is_gone_or_locked_is_answered_as_its_case
// test: a_new_file_whose_name_is_taken_is_answered_by_who_holds_it
// test: a_new_file_made_and_removed_here_before_its_commit_is_removed_in_cloud
// test: a_content_the_row_no_longer_has_is_not_sent

use std::sync::Arc;

use k1drive_cloud::{CloudError, CloudItemId};
use k1drive_tree::{ConfirmedItem, ContentHash, ItemMemory, ItemVersions, UploadSessionAddress};

use super::cloud_access::CloudAccess;
use super::cloud_refusal::{decide_plain_refusal, decide_read_refusal};
use super::confirmed_item::{to_confirmed_item, to_precondition_of_answer, KnownContent};
use super::content_transfer::{find_new_file_place, hash_content, ContentTarget, ContentTransfer, Limits, NewFilePlace, SendContentError, SentContent, TransferEnd};
use super::fail_store;
use super::lost_answers::{FailedRead, LostAnswerFate, LostAnswers, SentRequest};
use crate::mount::LocalContentFile;
use crate::sync_parts::cloud_space::CloudSpace;
use crate::sync_parts::running_steps::RunningSteps;
use crate::sync_parts::sending_holds::SendingHolds;
use crate::sync_parts::step_outcome::{StepFailure, StepOutcome, StepRefusal};

/// What sends a file's content.
#[derive(Clone)]
pub(crate) struct ContentUpload {
    cloud: CloudAccess,
    lost_answers: LostAnswers,
    transfer: ContentTransfer,
}

impl ContentUpload {
    pub fn new(cloud: CloudAccess, lost_answers: LostAnswers, sending_holds: Arc<SendingHolds>, cloud_space: Arc<CloudSpace>, running_steps: Arc<RunningSteps>, limits: Limits) -> Self {
        let transfer = ContentTransfer::new(cloud.drive_access().clone(), sending_holds, cloud_space, running_steps, limits);
        Self { cloud, lost_answers, transfer }
    }

    /// The content of `sent_hash` found in the cloud with no session to forget.
    fn describe_found_content(target: &ContentTarget, found: ConfirmedItem, sent_hash: ContentHash) -> SentContent {
        SentContent { item: found, sent_hash, ended_session: None, new_file_place: find_new_file_place(target).cloned() }
    }

    /// A `CloudError::ItemChanged` of an existing item: one read of the item. The hash of the whole
    /// file, there already, is this step's own earlier upload; anything else is `ItemChanged`.
    async fn follow_changed_item(&self, item: &ItemVersions, target: &ContentTarget, file: &Arc<LocalContentFile>) -> Result<SentContent, StepOutcome> {
        // A new file has no version that could have changed: nothing to read, and tried again.
        if let ContentTarget::NewFile(_) = target {
            return Err(StepOutcome::Refused(StepRefusal::Transient { detail: "the cloud answered that a new file changed".to_owned() }));
        }
        let sent_hash = hash_content(file, self.transfer.drive_of_target(item, target).content_hasher()).await?;
        match self.lost_answers.read_request_outcome(item, SentRequest::SendContent { sent_hash: &sent_hash, sent_size: file.size() }).await.map_err(FailedRead::into_outcome)? {
            LostAnswerFate::WentThrough(Some(found)) => Ok(Self::describe_found_content(target, found, sent_hash)),
            LostAnswerFate::WentThrough(None) | LostAnswerFate::DidNotGoThrough | LostAnswerFate::ItemChanged | LostAnswerFate::NameHeld { .. } => Err(StepOutcome::Refused(StepRefusal::ItemChanged)),
        }
    }

    /// Sends the content of `file` to `target` and answers what the cloud has of it, as
    /// the step's commit takes it; or why not: a taken name, which the runner decides, or
    /// the step's outcome.
    ///
    /// The transfer runs with the pool's upload slot ([`ContentTransfer::send`]). What it ends
    /// with is followed HERE, after the slot was let go, so that the runner is answered an outcome:
    /// - an `ItemChanged` of an existing item by one read of the item
    ///   ([`follow_changed_item`](Self::follow_changed_item)); the record of an empty file's request
    ///   goes when that finds no upload of this step's;
    /// - a gone session by [`follow_gone_session`](Self::follow_gone_session);
    /// - an answer lost to `send_empty_file` by [`follow_lost_answer`](Self::follow_lost_answer).
    ///
    /// Called by the runner's `run_send_new_file` and `run_send_content`.
    pub(crate) async fn send_content(&self, item: &ItemVersions, target: &ContentTarget, file: &Arc<LocalContentFile>) -> Result<SentContent, SendContentError> {
        if let ContentTarget::NewFile(place) = target {
            if !self.cloud.is_reached(&place.parent.drive_id) {
                return Err(StepOutcome::Failed(StepFailure::AnswerUnreadable { detail: format!("item {} is sent into a drive the folder does not reach", item.local_item_id) }).into());
            }
        }
        match self.cloud.run_transfer(file.size(), self.transfer.send(item, target, file)).await {
            Ok(sent) => Ok(sent),
            Err(TransferEnd::Ended(error)) => Err(error),
            Err(TransferEnd::ItemChanged { is_on_record }) => {
                let followed = self.follow_changed_item(item, target, file).await;
                if is_on_record && followed.is_err() {
                    self.transfer.forget_request_record(item).await?;
                }
                Ok(followed?)
            }
            Err(TransferEnd::SessionGone { target: session_target, address }) => Ok(self.follow_gone_session(item, &session_target, file, address).await?),
            Err(TransferEnd::AnswerLost { detail, requested_id }) => self.follow_lost_answer(item, target, detail, requested_id).await,
        }
    }

    /// Nothing certain was answered to the one request of an empty file, which stands on record:
    /// what became of it is read once (`LostAnswers::read_request_outcome`). When that read says
    /// nothing certain either, the record stands, and the step is `Transient`.
    async fn follow_lost_answer(&self, item: &ItemVersions, target: &ContentTarget, detail: String, requested_id: Option<CloudItemId>) -> Result<SentContent, SendContentError> {
        let id = item.local_item_id;
        let sent_hash = self.transfer.drive_of_target(item, target).content_hasher().finish();
        let request = match target {
            ContentTarget::NewFile(place) => SentRequest::SendNewFile { parent: &place.parent, name: &place.name, sent_hash: &sent_hash, sent_size: 0, requested_id: requested_id.as_ref() },
            ContentTarget::ExistingItem { .. } => SentRequest::SendContent { sent_hash: &sent_hash, sent_size: 0 },
        };
        let transient = || StepOutcome::Refused(StepRefusal::Transient { detail: detail.clone() });
        let fate = match self.lost_answers.read_request_outcome(item, request).await {
            Ok(fate) => fate,
            // The record stands: its item stays busy until it is settled.
            Err(FailedRead::NothingCertain(_)) => return Err(transient().into()),
            // Reading will never say what became of the request: the record goes, and a listing brings what the cloud has.
            Err(FailedRead::RefusedForCertain(outcome)) => {
                tracing::warn!("what became of the empty file sent for item {id} cannot be read from the cloud ({outcome:?}): a listing is what is left");
                self.transfer.forget_request_record(item).await?;
                return Err(StepOutcome::Refused(StepRefusal::ItemChanged).into());
            }
        };
        match fate {
            LostAnswerFate::WentThrough(Some(found)) => Ok(Self::describe_found_content(target, found, sent_hash.clone())),
            LostAnswerFate::WentThrough(None) | LostAnswerFate::DidNotGoThrough => {
                self.transfer.forget_request_record(item).await?;
                Err(transient().into())
            }
            LostAnswerFate::ItemChanged => {
                self.transfer.forget_request_record(item).await?;
                Err(StepOutcome::Refused(StepRefusal::ItemChanged).into())
            }
            LostAnswerFate::NameHeld { .. } => {
                self.transfer.forget_request_record(item).await?;
                Err(ContentTransfer::decide_name_exists(target))
            }
        }
    }

    /// The session is gone in the cloud: it is forgotten
    /// (`forget_ended_upload_session`); when the content sent is there already — the
    /// item for an existing one, the file at the session's own place for a new one,
    /// compared by the hash of the whole file (`LocalContentFile::hash`) —, it is the
    /// upload that went through (`LostAnswers::read_request_outcome`), answered with no
    /// session to forget; an existing
    /// item that is not as the step was planned from it — its content changed in the cloud,
    /// which ends its session, or it is gone — is `StepRefusal::ItemChanged`; otherwise
    /// the step answers `StepRefusal::UploadSessionGone`, and its next try opens a new
    /// session.
    async fn follow_gone_session(&self, item: &ItemVersions, target: &ContentTarget, file: &Arc<LocalContentFile>, address: UploadSessionAddress) -> Result<SentContent, StepOutcome> {
        let id = item.local_item_id;
        self.cloud.write_step_memory(move |memory| memory.forget_ended_upload_session(id, &address)).await?;
        let sent_hash = hash_content(file, self.transfer.drive_of_target(item, target).content_hasher()).await?;
        let request = match target {
            ContentTarget::NewFile(place) => SentRequest::SendNewFile { parent: &place.parent, name: &place.name, sent_hash: &sent_hash, sent_size: file.size(), requested_id: None },
            ContentTarget::ExistingItem { .. } => SentRequest::SendContent { sent_hash: &sent_hash, sent_size: file.size() },
        };
        match self.lost_answers.read_request_outcome(item, request).await.map_err(FailedRead::into_outcome)? {
            LostAnswerFate::WentThrough(Some(found)) => Ok(Self::describe_found_content(target, found, sent_hash)),
            // The cloud ends an existing item's session when the item's content changes meanwhile.
            LostAnswerFate::ItemChanged if matches!(target, ContentTarget::ExistingItem { .. }) => {
                tracing::info!("the upload session of item {id} ended with the item changed in the cloud");
                Err(StepOutcome::Refused(StepRefusal::ItemChanged))
            }
            LostAnswerFate::WentThrough(None) | LostAnswerFate::DidNotGoThrough | LostAnswerFate::ItemChanged | LostAnswerFate::NameHeld { .. } => {
                tracing::info!("the upload session of item {id} ended with its content not in the cloud: the upload starts over");
                Err(StepOutcome::Refused(StepRefusal::UploadSessionGone))
            }
        }
    }

    /// Before a new file is sent: the item an earlier upload of this item left with other content
    /// (`memory.mismatched_item`; nothing to do with none) is read (`read_item`) and: adopted —
    /// answered as sent, with no session and at the place the cloud has it — when it holds the hash
    /// of `file` after all and no row is bound to it (`ItemReader::find_bound_item`); removed
    /// (`remove_item`, guarded by the tags just read) when it is unchanged since that upload
    /// (`MismatchedItem::is_unchanged_since_upload`); left where it is when another changed it
    /// since, or the removal is answered that the item changed. Forgotten in each of these cases
    /// and when it is found gone — removed or gone by `StepMemory::forget_removed_mismatched_item`,
    /// which takes the cloud version of a row a listing made of it; adopted or another's by
    /// `forget_mismatched_item`, by the item's reference, drive and id —; a read or a removal that
    /// fails otherwise leaves it remembered and is the step's outcome.
    pub(crate) async fn remove_mismatched_item(&self, item: &ItemVersions, memory: &ItemMemory, file: &Arc<LocalContentFile>) -> Result<Option<SentContent>, StepOutcome> {
        let Some(left) = memory.mismatched_item.clone() else { return Ok(None) };
        // Removed or gone: the row a listing made of it loses its cloud version with it. Another's by now, or adopted: the cloud has it still.
        let forget = |is_gone: bool| {
            let forgotten = left.item.clone();
            self.cloud.write_step_memory(move |memory| if is_gone { memory.forget_removed_mismatched_item(&forgotten) } else { memory.forget_mismatched_item(&forgotten) })
        };
        if !self.cloud.is_reached(&left.item.drive_id) {
            return Err(StepOutcome::Failed(StepFailure::AnswerUnreadable { detail: format!("what an upload of item {} left is in a drive the folder does not reach", item.local_item_id) }));
        }
        let (left_id, drive) = (&left.item.item_id, self.cloud.drive_of(&left.item));
        // A slot around each request only: the hash between them reads the whole file.
        let read = self.cloud.ask(drive.read_item(left_id)).await;
        let found = match read {
            Ok(found) => found,
            Err(CloudError::NotFound) => {
                forget(true).await?;
                return Ok(None);
            }
            Err(error) => return Err(StepOutcome::Refused(decide_read_refusal(error))),
        };
        let sent_hash = hash_content(file, drive.content_hasher()).await?;
        if found.content.as_ref().and_then(|content| content.hash.as_ref()) == Some(&sent_hash) {
            let bound = left.item.clone();
            let is_bound = self.cloud.store.read_items(move |items| Ok(items.find_bound_item(&bound)?.is_some())).await.map_err(fail_store)?;
            if !is_bound {
                let adopted = to_confirmed_item(&found, &self.cloud.drive_id, KnownContent::Sent { size: file.size(), hash: &sent_hash }).map_err(StepOutcome::Failed)?;
                forget(false).await?;
                // A new file is no web link, and its name is one sent from here: the cloud has it
                // under that name.
                let new_file_place = Some(NewFilePlace { parent: adopted.parent.clone(), name: adopted.name.clone().into() });
                return Ok(Some(SentContent { item: adopted, sent_hash, ended_session: None, new_file_place }));
            }
        }
        let found_content_tag = found.content.as_ref().and_then(|content| content.content_tag.as_ref());
        if !left.is_unchanged_since_upload(found_content_tag, found.item_tag.as_ref()) {
            tracing::info!("what the cloud holds for item {} with other content was changed there since: it is left", item.local_item_id);
            forget(false).await?;
            return Ok(None);
        }
        let removed = self.cloud.ask(drive.remove_item(left_id, &to_precondition_of_answer(&found))).await;
        match removed {
            Ok(()) | Err(CloudError::NotFound) => {
                forget(true).await?;
                Ok(None)
            }
            // Another changed it between the read and the removal, and it is left.
            Err(CloudError::ItemChanged) => {
                forget(false).await?;
                Ok(None)
            }
            Err(error) => Err(StepOutcome::Refused(decide_plain_refusal(&error))),
        }
    }
}

#[cfg(test)]
mod tests;
