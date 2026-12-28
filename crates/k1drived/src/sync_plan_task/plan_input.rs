//! What the daemon tells a plan beside the rows, and what it makes of the plan's answer.
//! The rows are read, closed, planned and widened by `k1drive-tree`'s reading
//! (`k1drive_tree::plan_next_steps`), the one the convergence test plans through too; the daemon
//! tells it what only the daemon knows.
//!
//! **State owned:** none. Everything here runs inside ONE read closure of the plan's
//! reading connection (`Store::read_items_for_plan`), so one read transaction: the rows, the step
//! memory and the listing's state a plan is made from are of one moment, and no job of
//! the writer waits for it.
//!
//! **Answers for:** what the daemon tells the plan's reading — its running steps and the
//! directories they send into, what the task itself remembers of the steps towards the
//! folder and of the rows that failed (`next_tries`, voided by the rows of the reading),
//! what the check at start left (`items_left_by_start_up_check`), which the plan is TOLD
//! and answers as its own waits, and of each row given a name the cloud cannot hold, its
//! quiet time and whether it is open for writing — and the counts the task reports of the
//! same reading.
//!
//! **Tested without the rest**, over a store in memory:
// test: the_unsent_that_will_not_be_sent_by_themselves_are_the_refused_for_good_those_the_check_left_and_what_waits_for_them
// test: the_count_the_account_waits_for_leaves_out_what_will_not_be_sent_by_itself
// test: a_name_the_cloud_refuses_and_a_removal_not_answered_for_are_not_waited_for
// test: a_library_refuses_the_name_of_its_own_pages_in_its_root_alone

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use k1drive_cloud::NameRefusal;
use k1drive_tree::{find_wait_end, CallerFacts, CloudFileSystemId, CloudFileSystems, ContentVersion, Item, ItemFacts, ItemMemory, ItemPlace, ItemReader, ItemVersions, LocalItemId, CloudItemReference, PinnedFilesRead, Reason, SharedFolderHold, SyncPlan, SyncPlanInput, TreeError, WaitReason};

use super::local_step_tries::LocalStepTries;
use crate::cloud_drives::CloudDrives;

/// What a plan is given that does not change while the sync runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlanSettings {
    /// This computer's name, for a conflict copy's name.
    pub(crate) computer_name: String,
    /// How long after its last change a file's content is not sent, in seconds.
    pub(crate) quiet_time: i64,
    /// How many unsent items, and how many the cloud changed, are read at first.
    pub(crate) items_read_at_once: usize,
}

/// How long after its last change a file's content is not sent, in seconds: a program
/// that saves in several writes is not sent half-way.
pub(crate) const QUIET_TIME: i64 = 2;

/// How many unsent items, and how many the cloud changed, a plan reads at first; and how many
/// files of the queue of the pinned files to download it reads, always.
/// The number is not tuned and need not be: a plan reads rows of the store, which takes far less
/// time than sending what it plans, so the window never holds the sync back.
pub(crate) const ITEMS_READ_AT_ONCE: usize = 1000;

impl PlanSettings {
    /// The settings of a folder's sync: `computer_name` (the account's machine name, as a
    /// conflict copy's name holds it), [`QUIET_TIME`] and [`ITEMS_READ_AT_ONCE`]. What
    /// the owner of the folder's state gives a start (`FolderStartInput::settings`).
    pub(crate) fn of(computer_name: String) -> Self {
        PlanSettings { computer_name, quiet_time: QUIET_TIME, items_read_at_once: ITEMS_READ_AT_ONCE }
    }
}

/// What the daemon knows beside the rows when a plan is made, as values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DaemonFacts {
    /// Every item a step runs for (`RunningSteps::list_items`). The plan's
    /// `items_with_running_step` are these AND the items of the request records that
    /// stand, which the plan's reading reads (`CallerFacts::items_with_running_step`): a
    /// request to the cloud whose answer was lost, or that a stop or a kill of the daemon
    /// left between its request and its commit, is on record until what became of it was
    /// read from the cloud (`cloud_steps::lost_answers`).
    pub(crate) items_with_running_step: BTreeSet<LocalItemId>,
    /// The directories of the cloud the `MakeDirectory`, `SendNewFile` and `SendMove`
    /// running steps send into (`RunningSteps::list_destinations`:
    /// `RunningStep::destination` of each running step). Their rows, turned so in the
    /// plan's reading ([`gather_caller_facts`]), and the rows of the directories the
    /// request records that stand send into (`RecordedRequest::destination`), are the
    /// plan's `destinations_of_running_steps`.
    pub(crate) destinations_of_running_steps: Vec<CloudItemReference>,
    pub(crate) is_cloud_full: bool,
    /// Unix seconds: the plan's `now`.
    pub(crate) now: i64,
    /// The rows the check at start left (`StartCheckFindings::held_items`): the plan's
    /// `items_left_by_start_up_check`, those of them that are given.
    pub(crate) left_by_start_up_check: BTreeSet<LocalItemId>,
    /// The tries the task keeps of the steps towards the folder and of the rows that
    /// failed, as they are when the round begins: a copy. The round voids those whose rows
    /// changed or went ([`void_local_step_tries`]), and tells the plan the rest.
    pub(crate) local_step_tries: LocalStepTries,
    /// Where the read of the queue of the pinned files to download begins (`PinnedCursor`):
    /// the plan's `pinned_files_from`.
    pub(crate) pinned_files_from: Option<LocalItemId>,
    /// What holds back each shared folder (`SharedFolderStates::list_holds`): the plan's
    /// `shared_folder_holds`, with the first listing that has not ended added by its reading.
    pub(crate) shared_folder_holds: BTreeMap<CloudFileSystemId, SharedFolderHold>,
    pub(crate) settings: PlanSettings,
}

/// One round's plan, with what it was made from and what the task needs beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlannedRound {
    pub(crate) input: SyncPlanInput,
    pub(crate) plan: SyncPlan,
    /// What the steps remember of each item given, as its row still says it: what the
    /// answers are published with (a refusal for good).
    pub(crate) memories: BTreeMap<LocalItemId, ItemMemory>,
    /// The task's tries of `facts.local_step_tries` that the rows of this reading still
    /// say (`LocalStepTries::void_by_rows`): what the task keeps from now on, in place of
    /// what it gave. Nothing else changes them between the two: the loop that makes the
    /// plan is the loop that settles the steps.
    pub(crate) local_step_tries: LocalStepTries,
    /// How many items the cloud has that the folder cannot show, of the same reading as the
    /// plan: `SkippedCount`, of which the store keeps no total.
    pub(crate) not_shown_count: u64,
    /// How many changes are unsent and will be sent without the user doing anything, of
    /// the same reading: every unsent change (`ItemReader::count_unsent`) but those this
    /// plan answers will not be sent by themselves ([`count_unsent_not_to_send`]). What
    /// the task reports after the plan (`SyncPlanTaskParts::unsent_count_report`), and
    /// what a kept wish for read-only waits for to be 0. NOT the count a Forget warns
    /// with (`UnsyncedItems::count_unsent`), which is of every unsent change.
    pub(crate) unsent_to_send_count: u64,
    /// How many unsent items this plan answers will not be sent by themselves
    /// ([`count_unsent_not_to_send`]): what the task publishes with the answers
    /// (`PublishedPlan::publish_unsent_not_to_send_count`).
    pub(crate) unsent_not_to_send_count: u64,
    /// What the reading read of the queue of the pinned files to download: where the next
    /// read begins, and whether this one was full (`PinnedCursor::note_read`).
    pub(crate) pinned_files_read: PinnedFilesRead,
}

/// The round's plan, in ONE read closure (`Store::read_items`): voids the task's tries
/// whose rows changed or went ([`void_local_step_tries`]), has `k1drive-tree`'s reading
/// read, close and plan the rows (`k1drive_tree::plan_next_steps`), told what the daemon
/// knows ([`gather_caller_facts`], [`describe_item`]), and counts, of the same reading, the
/// folder's items and what is unsent ([`count_unsent_not_to_send`]). It must not await and
/// reads nothing but the store; of `drives` it is asked only which names each refuses.
pub(crate) fn plan_round(items: &ItemReader<'_>, facts: &DaemonFacts, drives: &CloudDrives) -> Result<PlannedRound, TreeError> {
    let local_step_tries = void_local_step_tries(items, &facts.local_step_tries)?;
    let caller_facts = gather_caller_facts(items, facts, &local_step_tries)?;
    let quiet_time = facts.settings.quiet_time;
    let file_systems = items.read_cloud_file_systems()?;
    let reading = k1drive_tree::plan_next_steps(items, &caller_facts, &|row| describe_item(row, quiet_time, facts.now, drives, &file_systems))?;
    let not_shown_count = items.count_items_not_shown()?;
    let unsent_count = items.count_unsent()?.count;
    let unsent_not_to_send_count = count_unsent_not_to_send(&reading.input, &reading.plan, &reading.memories);
    let unsent_to_send_count = unsent_count.saturating_sub(unsent_not_to_send_count);
    Ok(PlannedRound {
        input: reading.input,
        plan: reading.plan,
        memories: reading.memories,
        local_step_tries,
        not_shown_count,
        unsent_to_send_count,
        unsent_not_to_send_count,
        pinned_files_read: reading.pinned_files_read,
    })
}

/// What the plan's reading is told of the folder: `facts`, with each destination of a
/// running step turned into its row (`find_bound_item`: one cloud no row is bound to
/// any more is none), and the task's tries of `local_step_tries`, already voided by the
/// rows of this reading (`LocalStepTries::list_next_tries`).
fn gather_caller_facts(items: &ItemReader<'_>, facts: &DaemonFacts, local_step_tries: &LocalStepTries) -> Result<CallerFacts, TreeError> {
    let mut destinations_of_running_steps = BTreeSet::new();
    for destination in &facts.destinations_of_running_steps {
        destinations_of_running_steps.extend(items.find_bound_item(destination)?.map(|row| row.local_item_id));
    }
    Ok(CallerFacts {
        items_with_running_step: facts.items_with_running_step.clone(),
        destinations_of_running_steps,
        is_cloud_full: facts.is_cloud_full,
        now: facts.now,
        computer_name: facts.settings.computer_name.clone(),
        items_left_by_start_up_check: facts.left_by_start_up_check.clone(),
        next_tries: local_step_tries.list_next_tries(),
        items_read_at_once: facts.settings.items_read_at_once,
        pinned_files_from: facts.pinned_files_from,
        shared_folder_holds: facts.shared_folder_holds.clone(),
    })
}

/// What the daemon knows of `row`, a row the plan's reading gives: a name its drive cannot
/// hold ([`find_name_refusal`]); for an unsent content, when its quiet time ends
/// ([`decide_quiet_until`]); and whether a program holds it open for writing, which the
/// row itself says: it keeps the content from before its first writer until the last
/// writer closed (`content_before_write`). Pure.
fn describe_item(row: &Item, quiet_time: i64, now: i64, drives: &CloudDrives, file_systems: &CloudFileSystems) -> ItemFacts {
    let local = row.local.as_ref();
    let name_refusal = local.and_then(|local| local.place.as_ref()).and_then(|place| find_name_refusal(drives, file_systems, place, row.cloud_file_system));
    let quiet_until = local.and_then(|local| local.content.as_ref()).filter(|_| row.unsent_since.is_some()).and_then(|content| decide_quiet_until(content, quiet_time, now));
    ItemFacts { name_refusal, quiet_until, is_open_for_writing: row.content_before_write.is_some() }
}

/// How many of the unsent items `plan` was given will not be sent by themselves: those the
/// check at start left (`WaitReason::StartUpCheck`), those the cloud refuses for good as
/// they are (a wait for the user, with a refusal kept in `memories`), those that wait for
/// something that does not end by itself ([`does_wait_for_user_end_by_itself`]: a name the
/// cloud cannot hold, a shared folder its owner made view-only), and those that wait for such
/// an item (a file made in a directory the cloud refuses), however long the chain. Pure.
pub(crate) fn count_unsent_not_to_send(input: &SyncPlanInput, plan: &SyncPlan, memories: &BTreeMap<LocalItemId, ItemMemory>) -> u64 {
    let waits: BTreeMap<LocalItemId, &WaitReason> = plan.waits.iter().map(|wait| (wait.item, &wait.reason)).collect();
    let is_not_to_send = |item: LocalItemId| match find_wait_end(&waits, item) {
        Some((_, WaitReason::StartUpCheck)) => true,
        Some((refused, WaitReason::User(reason))) => !does_wait_for_user_end_by_itself(reason) || memories.get(&refused).is_some_and(|memory| memory.refusal.is_some()),
        Some((_, WaitReason::AnotherItem(_) | WaitReason::ItemNotGiven(_) | WaitReason::Time { .. } | WaitReason::RunningStep | WaitReason::Listing | WaitReason::ItemsInDirectoryNotGiven(_))) | None => false,
    };
    input.items.iter().filter(|item| item.unsent_since.is_some() && is_not_to_send(item.local_item_id)).count() as u64
}

/// Whether a wait for the user (`WaitReason::User`) for `reason` ends with nobody doing anything
/// about the item: the program that holds the file open closes it, a read of the quota finds
/// space, the first listing of a shared folder is made. What waits for the person, or for the
/// owner of a shared folder, does not: a kept wish for read-only never waits for it. Pure.
fn does_wait_for_user_end_by_itself(reason: &Reason) -> bool {
    match reason {
        Reason::OpenForWriting | Reason::WaitingForSpace | Reason::TooBig(_) | Reason::BeingChecked => true,
        // Tried again at a time: the plan answers these with `WaitReason::Time`.
        Reason::Quota
        | Reason::OwnerFull
        | Reason::Locked
        | Reason::NotFound
        | Reason::Changed
        | Reason::ChangedAgain
        | Reason::Hash
        | Reason::Paused
        | Reason::SessionOpen
        | Reason::SessionEnded
        | Reason::NameHeld
        | Reason::QuietTime
        | Reason::Network
        | Reason::LocalIo
        | Reason::Store
        | Reason::Failed => true,
        Reason::NameCharacters | Reason::NameSpaces | Reason::NameReserved | Reason::NameNotUtf8 | Reason::TooLarge => false,
        Reason::Forbidden | Reason::Refused(_) | Reason::NotAllowed(_) | Reason::Blocked | Reason::NotReadOnDisk => false,
        // A shared folder its owner made view-only, one the account has no consent for, one that
        // cannot be reached or listed, a directory the cloud does not get, a removal not answered for.
        Reason::SharedReadOnly | Reason::NotGranted | Reason::Parent | Reason::RemovalNotConfirmed => false,
        // A reason in no table: nothing says that it ends.
        Reason::Other(_) => false,
    }
}

/// The task's tries that the rows still say: reads the row of every item a kept try was
/// planned from (`LocalStepTries::list_items`, `ItemReader::find_item`, `ItemVersions::of`
/// — an item that was not given to the plan too: a try is void by its rows, not by what
/// the plan reads this round) and leaves out every try one of whose rows went or is
/// another piece of work (`LocalStepTries::void_by_rows`). As many reads by id as there
/// are rows of steps that failed.
pub(crate) fn void_local_step_tries(items: &ItemReader<'_>, local_step_tries: &LocalStepTries) -> Result<LocalStepTries, TreeError> {
    let mut rows = BTreeMap::new();
    for item in local_step_tries.list_items() {
        if let Some(row) = items.find_item(item)? {
            rows.insert(item, ItemVersions::of(&row));
        }
    }
    let mut said = local_step_tries.clone();
    said.void_by_rows(&rows);
    Ok(said)
}

/// When the quiet time of a file with this local content ends, Unix seconds; `None` when
/// it ended. Pure. Counted from the content's modification time, which the last close
/// wrote from the backing file, and never later than `now + quiet_time` for a file whose
/// time is in the future. (A tool that sets old times loses the quiet time, which costs
/// a step that ends `ContentChanged`.)
pub(crate) fn decide_quiet_until(content: &ContentVersion, quiet_time: i64, now: i64) -> Option<i64> {
    let (changed_at, _) = content.mtime();
    let until = changed_at.saturating_add(quiet_time).min(now.saturating_add(quiet_time));
    (until > now).then_some(until)
}

/// Why the drive an item of `file_system` is in cannot hold it at `place`, when it cannot
/// (`CloudDrive::refuse_name`; the drive of a shortcut's target for what is in it): the
/// reason a row blocked for it holds, which the window and the CLI word.
pub(crate) fn find_name_refusal(drives: &CloudDrives, file_systems: &CloudFileSystems, place: &ItemPlace, file_system: CloudFileSystemId) -> Option<Reason> {
    let (file_system, is_in_root) = file_systems.find_drive_place(place.parent_local_item_id, file_system);
    let drive = file_systems.find(file_system).map_or_else(|| Arc::clone(drives.own()), |found| drives.of(&found.folder.drive_id));
    drive.refuse_name(&place.name, is_in_root).map(|refusal| match refusal {
        NameRefusal::Characters => Reason::NameCharacters,
        NameRefusal::Spaces => Reason::NameSpaces,
        NameRefusal::Reserved => Reason::NameReserved,
        NameRefusal::NotUtf8 => Reason::NameNotUtf8,
    })
}

#[cfg(test)]
pub(crate) mod tests;
