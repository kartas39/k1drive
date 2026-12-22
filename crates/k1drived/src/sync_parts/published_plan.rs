//! What the plan's task last answered for each item it planned: what the bus and the
//! mount read of the plan without asking the task.
//!
//! **State owned:** the last plan's answer per item, with how many unsent items that plan
//! answered will not be sent by themselves, and the directories with an item below them
//! that is shown as blocked by those answers, and nothing else: which steps run is
//! `RunningSteps`', what holds all sending is `SendingHolds`'. Written by the plan's task
//! alone ([`PublishedPlan::publish`]); read by the queue's answers
//! (`upload_queue`) and by the mount's `user.k1drive.sync`. It is here,
//! below the mount, because the mount reads it and must not know the task.
//!
//! **Answers for:** what the window and `k1drivectl` show: the first of the
//! three sources — the plan's answer for each unsent item. An item the last plan was not
//! given has no answer here. Which emblems turn when a plan replaces the one before
//! ([`PublishedPlan::publish`]), and which items are shown blocked ([`list_shown_blocked`]).
//!
//! **Tested without the rest:**
// test: what_was_published_is_read_back_per_item
// test: a_new_plan_replaces_the_answers_of_the_one_before
// test: only_a_refusal_for_good_and_a_wait_for_the_user_that_needs_the_user_are_shown_blocked
// test: the_directories_with_a_blocked_item_below_are_replaced_and_those_that_turned_are_answered
// test: the_items_that_turned_are_those_whose_mark_is_another_by_the_new_plan
// test: the_blocked_items_are_those_answered_blocked_and_those_refused_for_good

use std::collections::{BTreeMap, BTreeSet};

use k1drive_tree::{ExclusionReason, Group, LocalItemId, PlanFault, Reason, WaitReason};

use super::running_steps::StepClass;

/// What the plan answers for one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemAnswer {
    /// A step of this class is planned and can run.
    Planned(StepClass),
    /// It waits, as the plan said: for another item, a time, the user, a running step, a
    /// listing. What the steps remember and what the check at start holds are among the
    /// plan's own waits: the plan is told them.
    Waiting(WaitReason),
    /// The plan leaves it out by a rule.
    Excluded(ExclusionReason),
    /// The plan is at fault about it.
    Fault(PlanFault),
}

/// Whether an unsent item is shown as BLOCKED — needing the user —, the one rule for the
/// queue's word (`upload_queue::decide_queue_state`) and for the emblem
/// (`mount::item_lookup::decide_sync_mark`). Pure. True when the step memory keeps a
/// refusal for good of the item as it is (`has_refusal_for_good`:
/// `ItemMemory::refusal` is some, given to the last plan or not), or `answer` is
/// `WaitReason::User(reason)` with a reason that neither waits for space
/// (`Reason::waits_for_space`) nor is of the group `waiting` (`Reason::group`).
/// False for everything else: a file open for writing, a wait for space, a read-only
/// folder's wait, an item the check at start left and one the plan is at fault about
/// (neither is called blocked), every wait for a time, another
/// item or a listing, a planned step, and no answer. Both callers give the two values
/// from one read: the queue from its entry (`UnsentEntry::answer`, `memory`), the mount
/// in the read of the row for `user.k1drive.sync` (`ItemReader::find_item_memory` in
/// `ItemLookup::read_xattr_facts`, with `PublishedPlan::find_answer`).
pub(crate) fn decide_is_shown_blocked(answer: Option<&ItemAnswer>, has_refusal_for_good: bool) -> bool {
    if has_refusal_for_good {
        return true;
    }
    match answer {
        None => false,
        Some(ItemAnswer::Planned(_)) => false,
        Some(ItemAnswer::Excluded(ExclusionReason::NameIgnored | ExclusionReason::CannotBeShown)) => false,
        // An item an upload left in the cloud is the daemon's own to remove: nothing for the user to do.
        Some(ItemAnswer::Excluded(ExclusionReason::LeftByUpload)) => false,
        // An item the plan is at fault about is being checked, not blocked.
        Some(ItemAnswer::Fault(_)) => false,
        Some(ItemAnswer::Waiting(wait)) => match wait {
            WaitReason::User(reason) => decide_is_reason_shown_blocked(reason),
            // An item the check at start left could not be read on disk, and is not called blocked.
            WaitReason::StartUpCheck => false,
            WaitReason::AnotherItem(_) | WaitReason::ItemNotGiven(_) | WaitReason::Time { .. } | WaitReason::RunningStep | WaitReason::Listing | WaitReason::ItemsInDirectoryNotGiven(_) => false,
        },
    }
}

/// What the emblem of an unsent item takes from the plan's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnswerMark {
    /// A rule leaves the item out: it has no sync mark.
    LeftOut,
    Blocked,
    /// Its emblem is that of an item that goes up by itself.
    Pending,
}

/// The mark by `answer`, as `item_lookup::decide_sync_mark` makes it of an item that is not
/// refused for good. An item with no answer is pending. Pure.
fn decide_answer_mark(answer: Option<&ItemAnswer>) -> AnswerMark {
    match answer {
        Some(ItemAnswer::Excluded(_)) => AnswerMark::LeftOut,
        _ if decide_is_shown_blocked(answer, false) => AnswerMark::Blocked,
        Some(ItemAnswer::Planned(_) | ItemAnswer::Waiting(_) | ItemAnswer::Fault(_)) | None => AnswerMark::Pending,
    }
}

/// The items whose mark by the answers `after` is another than by those `before`. Pure.
fn list_turned(before: &BTreeMap<LocalItemId, ItemAnswer>, after: &BTreeMap<LocalItemId, ItemAnswer>) -> BTreeSet<LocalItemId> {
    let decide_mark = |answers: &BTreeMap<LocalItemId, ItemAnswer>, item: &LocalItemId| decide_answer_mark(answers.get(item));
    before.keys().chain(after.keys()).copied().filter(|item| decide_mark(before, item) != decide_mark(after, item)).collect()
}

/// The items shown blocked by `answers` and by `refused`, those refused for good
/// ([`decide_is_shown_blocked`]): of the items answered and of the refused, so that one refused
/// is blocked with no answer. What the directories blocked below are read for
/// ([`PublishedPlan::publish`]). Pure.
pub(crate) fn list_shown_blocked(answers: &BTreeMap<LocalItemId, ItemAnswer>, refused: &BTreeSet<LocalItemId>) -> Vec<LocalItemId> {
    let items: BTreeSet<LocalItemId> = answers.keys().chain(refused).copied().collect();
    items.into_iter().filter(|item| decide_is_shown_blocked(answers.get(item), refused.contains(item))).collect()
}

/// Whether a wait for the user with `reason` is shown as blocked: not the reason of an item the check at start left
/// (`Reason::NotReadOnDisk`) nor of one the plan is at fault about
/// (`Reason::BeingChecked`) — which comes before the groups —, not
/// a wait for space, and not a reason of the group `waiting`. Pure.
fn decide_is_reason_shown_blocked(reason: &Reason) -> bool {
    match reason {
        // Before the rule of the groups: an item the check at start left reads "could not be read on disk" and one the plan is at fault about "being checked", and neither is ever shown blocked, whatever group its reason is of.
        Reason::NotReadOnDisk | Reason::BeingChecked => return false,
        _ => {}
    }
    if reason.waits_for_space() {
        return false;
    }
    match reason.group() {
        Some(Group::Waiting) => false,
        Some(Group::OneAction) => true,
        Some(Group::PerFile) => true,
        // A reason in no table needs the user: nothing says it goes up by itself.
        None => true,
    }
}

/// The plan's answers of one folder.
pub(crate) struct PublishedPlan {
    answers: std::sync::RwLock<BTreeMap<LocalItemId, ItemAnswer>>,
    /// How many unsent items the last plan answered will not be sent by themselves
    /// (`plan_input::count_unsent_not_to_send`); 0 before the first plan.
    unsent_not_to_send_count: std::sync::atomic::AtomicU64,
    /// The directories above an item the folder shows, unsent and shown as blocked by the
    /// last answers ([`decide_is_shown_blocked`]): what a folder's sync mark says
    /// `blocked` by.
    blocked_below: std::sync::RwLock<BTreeSet<LocalItemId>>,
}

impl PublishedPlan {
    /// Nothing published: before the first plan. Made by the folder's start and given to
    /// the mount's setup and to the plan's task.
    pub fn new() -> Self {
        PublishedPlan { answers: std::sync::RwLock::default(), unsent_not_to_send_count: std::sync::atomic::AtomicU64::new(0), blocked_below: std::sync::RwLock::default() }
    }

    /// The plan made now replaces the one before: its `answers`, and the directories with an
    /// item below them shown as blocked (`blocked_below`; `None` when they could not be read:
    /// those before stay). Answers the items whose emblem turned by it, the directories among
    /// them, for whoever watches the folder; not those a refusal for good came to or left,
    /// which the store tells (`k1drive_tree::EmblemChanges`). Called by the plan's task after
    /// each plan.
    pub(crate) fn publish(&self, answers: BTreeMap<LocalItemId, ItemAnswer>, blocked_below: Option<BTreeSet<LocalItemId>>) -> BTreeSet<LocalItemId> {
        let mut turned = {
            let mut before = crate::panic::write(&self.answers);
            let turned = list_turned(&before, &answers);
            *before = answers;
            turned
        };
        if let Some(blocked_below) = blocked_below {
            let mut before = crate::panic::write(&self.blocked_below);
            turned.extend(before.symmetric_difference(&blocked_below));
            *before = blocked_below;
        }
        turned
    }

    /// The last plan answered that `count` unsent items will not be sent by themselves.
    /// Called by the plan's task with the answers of each plan.
    pub fn publish_unsent_not_to_send_count(&self, count: u64) {
        self.unsent_not_to_send_count.store(count, std::sync::atomic::Ordering::SeqCst);
    }

    /// How many unsent items the last plan answered will not be sent by themselves: what
    /// the folder takes off every unsent change when its account asks how many are left
    /// to send (`AccountFolder::count_unsent_to_send`), so that the account asks the count
    /// the plan reports.
    pub(crate) fn count_unsent_not_to_send(&self) -> u64 {
        self.unsent_not_to_send_count.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The items another item waits for, as the last plan answered (`WaitReason::AnotherItem`):
    /// what a landing of one of them makes a plan for (`step_settlement::is_landing_alone`).
    pub(crate) fn list_items_waited_for(&self) -> BTreeSet<LocalItemId> {
        let answers = crate::panic::read(&self.answers);
        answers
            .values()
            .filter_map(|answer| match answer {
                ItemAnswer::Waiting(WaitReason::AnotherItem(waited_for)) => Some(*waited_for),
                ItemAnswer::Waiting(_) | ItemAnswer::Planned(_) | ItemAnswer::Excluded(_) | ItemAnswer::Fault(_) => None,
            })
            .collect()
    }

    /// The answer for `item`, when the last plan was given it. Called by the queue's
    /// answers per entry and by the mount for the sync mark.
    pub(crate) fn find_answer(&self, item: LocalItemId) -> Option<ItemAnswer> {
        crate::panic::read(&self.answers).get(&item).cloned()
    }

    /// Every answer, by item.
    pub(crate) fn list_answers(&self) -> BTreeMap<LocalItemId, ItemAnswer> {
        crate::panic::read(&self.answers).clone()
    }

    /// Whether an item below `directory` is shown as blocked. Called by the mount for the
    /// sync mark of a directory.
    pub(crate) fn is_blocked_below(&self, directory: LocalItemId) -> bool {
        crate::panic::read(&self.blocked_below).contains(&directory)
    }
}

#[cfg(test)]
mod tests;
