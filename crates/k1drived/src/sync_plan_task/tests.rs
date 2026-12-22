//! What the plan's task publishes and announces, over the mount's fixture with its
//! stand-in for the runners, its poll handle and its clock: the queue's status after a
//! plan, after a settled round and at the tick, and what a settlement wrote and changed.

use std::sync::Mutex;

use k1drive_tree::{ActivityKind, ActivityRow, ConflictRow, ItemVersions, LocalItemId};

use super::*;
use crate::mount::item_fixture::ItemFixture;
use crate::cloud_steps::lost_answers::LostAnswers;
use crate::status::snapshot::{DiskSpaceShortage, UploadQueueStatus, SyncSnapshot};

/// A call of the task's announcer of marks: the items, and whether a step ran for any of
/// them when it was called.
type MarksCall = (Vec<LocalItemId>, bool);

/// A plan's task over the fixture, and what it tells that a test reads.
struct TaskFixture {
    fixture: ItemFixture,
    task: Arc<SyncPlanTask>,
    state: SyncStateHandle,
    marks_calls: Arc<Mutex<Vec<MarksCall>>>,
    /// The unsent counts the task told, in order; the last is watched.
    unsent_counts: Arc<Mutex<Vec<u64>>>,
    last_unsent_count: tokio::sync::watch::Sender<Option<u64>>,
    after_folder_steps: Arc<tokio::sync::Notify>,
    /// How often the task asked its reader of the quota.
    quota_read_count: Arc<AtomicUsize>,
    /// What the task's reader of the free space answers, in bytes: plenty, until a test
    /// says otherwise.
    free_space: Arc<Mutex<Option<u64>>>,
    /// The files the task had downloaded because the cloud rewrote what was sent of them.
    files_downloaded: Arc<Mutex<Vec<LocalItemId>>>,
    /// What the task tells of the uploads that ended.
    transfer_ends: TransferEnds,
    /// Kept for as long as the task: the fake OneDrive the cancellations of sessions ask.
    _fake_onedrive: crate::fake_onedrive::FakeGraph,
}

impl TaskFixture {
    /// The task, not running: a test calls what it publishes by, or runs its loop.
    fn new() -> Self {
        let fixture = ItemFixture::new();
        let fake_onedrive = fixture.runtime().block_on(fixture.start_fake_onedrive());
        let graph = fixture.cloud_access(&fake_onedrive);
        let drive = Arc::clone(graph.own_drive());
        let mut snapshot = SyncSnapshot::default();
        snapshot.folder.root_path = fixture.folder().display().to_string();
        let state = SyncStateHandle::new(snapshot);
        let (marks_calls, unsent_counts, after_folder_steps) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())), Arc::new(tokio::sync::Notify::new()));
        let marks_announcer = {
            let (marks_calls, running_steps) = (Arc::clone(&marks_calls), Arc::clone(&fixture.running_steps));
            Arc::new(move |items: Vec<LocalItemId>| {
                let is_step_running = items.iter().any(|item| running_steps.has_running_step(*item));
                marks_calls.lock().unwrap().push((items, is_step_running));
            })
        };
        let last_unsent_count = tokio::sync::watch::Sender::new(None);
        let quota_read_count = Arc::new(AtomicUsize::new(0));
        let transfer_ends = TransferEnds::default();
        let unsent_count_report = {
            let (unsent_counts, last_unsent_count) = (Arc::clone(&unsent_counts), last_unsent_count.clone());
            Arc::new(move |unsent| {
                unsent_counts.lock().unwrap().push(unsent);
                last_unsent_count.send_replace(Some(unsent));
            })
        };
        let free_space = Arc::new(Mutex::new(Some(u64::MAX)));
        let files_downloaded = Arc::new(Mutex::new(Vec::new()));
        let task = SyncPlanTask::new(SyncPlanTaskParts {
            store: fixture.store.clone(),
            sync_plan_wake: Arc::clone(&fixture.sync_plan_wake),
            shared_folder_states: Arc::clone(&fixture.shared_folder_states),
            step_runners: {
                let files_downloaded = Arc::clone(&files_downloaded);
                StepRunners { download_sent_file: Arc::new(move |item| files_downloaded.lock().unwrap().push(item.local_item_id)), ..fixture.step_runners_stand_in() }
            },
            session_cancellations: SessionCancellations::new(graph.clone(), LostAnswers::new(graph, Arc::clone(&fixture.tree_lock)), Arc::clone(&fixture.running_steps)),
            running_steps: Arc::clone(&fixture.running_steps),
            sending_holds: Arc::clone(&fixture.sending_holds),
            cloud_space: Arc::clone(&fixture.cloud_space),
            rewritten_files: Arc::default(),
            published_plan: Arc::clone(&fixture.published_plan),
            poll: fixture.poll_handle().0,
            pool: Arc::clone(&fixture.pool),
            state: state.clone(),
            settings: PlanSettings { computer_name: "here".into(), quiet_time: 0, items_read_at_once: 100 },
            start_check: StartCheckFindings { held_items: BTreeSet::new(), has_unread_part: false, unresolved_path_count: 0, bound_by_mark_in: BTreeSet::new() },
            folder: fixture.folder(),
            clock: fixture.clock(),
            quota_reader: {
                let quota_read_count = Arc::clone(&quota_read_count);
                Arc::new(move || {
                    quota_read_count.fetch_add(1, Ordering::SeqCst);
                    Box::pin(async { None })
                })
            },
            drive: Arc::clone(&drive),
            activity: Arc::new(Activity::new(state.clone())),
            transfer_ends: transfer_ends.clone(),
            marks_announcer,
            after_folder_steps: Some(Arc::clone(&after_folder_steps)),
            unsent_count_report,
            free_space_reader: {
                let free_space = Arc::clone(&free_space);
                Arc::new(move || *free_space.lock().unwrap())
            },
            free_space_reserve_reader: Arc::new(|| disk_space::count_reserve_bytes(10)),
        });
        // The store's totals reach the state as the mount's build has them do.
        crate::status::store_totals::StoreTotals::new(state.clone()).watch(&fixture.store, Some(4096), fixture.folder()).expect("the store is watched");
        TaskFixture { fixture, task, state, marks_calls, unsent_counts, last_unsent_count, after_folder_steps, quota_read_count, free_space, files_downloaded, transfer_ends, _fake_onedrive: fake_onedrive }
    }

    fn upload_queue(&self) -> UploadQueueStatus {
        self.state.get().upload_queue
    }

    /// Publishes the queue's status as the loop does, with the task's parts.
    fn publish_queue_status(&self, is_counts_read: bool) {
        self.fixture.runtime().block_on(crate::upload_queue::publish_queue_status(&self.task.upload_queue_parts(), &self.task.listed_uploads, is_counts_read));
    }

    /// Waits until what the task published says `is_reached`: the state is watched, no
    /// time is waited for. A minute bounds a test that would hang.
    async fn wait_for_state(&self, what: &str, is_reached: impl Fn(&SyncSnapshot) -> bool) {
        let mut published = self.state.subscribe();
        let reached = tokio::time::timeout(Duration::from_secs(60), published.wait_for(|snapshot| is_reached(snapshot))).await;
        assert!(reached.is_ok_and(|reached| reached.is_ok()), "the task never published {what}: {:?}", self.state.get());
    }

    fn running_step(item: LocalItemId, class: StepClass, sent: u64, total: u64) -> RunningStep {
        RunningStep { id: 0, class, item, other_items: Vec::new(), destination: None, sent, total }
    }
}

/// A folder's mark says "blocked" by the items below it that show it: an item left here
/// shows no mark, so a refusal it still holds puts none on the folders above it.
#[test]
fn the_folders_above_a_blocked_item_with_a_mark_are_blocked_and_none_above_one_left_here() {
    let fixture = ItemFixture::new();
    let docs = fixture.make_own_directory("docs").local_item_id;
    let blocked = fixture.make_own_file("docs/a.txt", b"a").local_item_id;
    let other = fixture.make_own_directory("other").local_item_id;
    let left_here = fixture.make_own_file("other/notes.tmp", b"ignored by *.tmp").local_item_id;
    let found = fixture.runtime().block_on(find_directories_above_blocked(&fixture.store, vec![blocked, left_here])).expect("the rows are read");
    assert!(found.contains(&docs) && !found.contains(&other), "{found:?}");
}

#[test]
fn the_progress_tick_comes_a_second_on_while_a_step_sends_content_and_at_no_other_time() {
    let step = |class| TaskFixture::running_step(LocalItemId::new(5), class, 0, 0);
    assert_eq!(decide_progress_tick(&[], 100), None, "nothing runs");
    assert_eq!(decide_progress_tick(&[step(StepClass::Content)], 100), Some(101));
    for class in [StepClass::Metadata, StepClass::Download, StepClass::Folder, StepClass::Hash, StepClass::Row] {
        assert_eq!(decide_progress_tick(&[step(class)], 100), None, "{class:?} has no bytes to publish");
        assert_eq!(decide_progress_tick(&[step(class), step(StepClass::Content)], 100), Some(101), "{class:?} beside an upload");
    }
    assert_eq!(decide_progress_tick(&[step(StepClass::Content)], i64::MAX), Some(i64::MAX), "the last second there is");
}

/// An upload `Transfers.Uploads` listed is told ended, as its step is settled, under the
/// number and the path it was listed with last — also when its file went meanwhile, which
/// drops it from the list; a step that was never listed ends unsaid.
#[test]
fn an_upload_that_was_listed_is_told_ended_as_its_step_is_settled() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let run = fixture.runtime();
    let file = fixture.make_own_file("first.txt", b"12345").local_item_id;
    let mut ends = task_fixture.transfer_ends.subscribe();
    let settle_as = |item, outcome| {
        let ended = EndedStep { step: SyncStep::Cloud(k1drive_tree::CloudStep::SendContent { item }), outcome, plan_count_at_start: 0 };
        run.block_on(task.settle_steps(vec![ended]));
    };
    let settle = |outcome| settle_as(fixture.versions_of(file), outcome);

    assert!(fixture.running_steps.begin(TaskFixture::running_step(file, StepClass::Content, 2, 5)));
    task_fixture.publish_queue_status(true);
    let listed = task_fixture.upload_queue().uploads;
    settle(StepOutcome::NotRun(StepObstacle::OpenForWriting));
    let told = TransferEnd { direction: Direction::Upload, id: listed[0].id, path: listed[0].path.clone(), outcome: k1drive_dbus::TransferOutcome::Retry, reason: Reason::OpenForWriting.to_string() };
    assert_eq!(ends.try_recv().ok(), Some(told));
    assert!(!fixture.running_steps.has_running_step(file), "settled");

    // Begun and settled with no publish between: another number than the one listed.
    assert!(fixture.running_steps.begin(TaskFixture::running_step(file, StepClass::Content, 0, 5)));
    settle(StepOutcome::NotRun(StepObstacle::SendingStopped));
    assert!(ends.try_recv().is_err(), "never listed, nothing to end");

    // Listed, renamed, then removed while it is sent: the list drops it, its end still comes.
    assert!(fixture.running_steps.begin(TaskFixture::running_step(file, StepClass::Content, 1, 5)));
    task_fixture.publish_queue_status(true);
    fixture.move_here(file, "renamed.txt");
    task_fixture.publish_queue_status(true);
    let renamed = task_fixture.upload_queue().uploads;
    assert_eq!(renamed.iter().map(|upload| upload.path.clone()).collect::<Vec<_>>(), [fixture.disk_path("renamed.txt").display().to_string()]);
    let versions = fixture.versions_of(file);
    fixture.remove_here(file);
    task_fixture.publish_queue_status(true);
    assert_eq!(task_fixture.upload_queue().uploads, [], "a file gone has no path to list");
    settle_as(versions, StepOutcome::NotRun(StepObstacle::SendingStopped));
    let told = ends.try_recv().expect("the end of what was listed");
    assert_eq!((told.id, told.path, told.outcome), (renamed[0].id, renamed[0].path.clone(), k1drive_dbus::TransferOutcome::Stopped));
    assert!(ends.try_recv().is_err(), "told once");
}

/// A stop aborts the step of a listed upload: its end is told `stopped` there, once, though
/// no outcome of the step is settled — and one settled after all finds it told.
#[test]
fn the_upload_of_a_listed_step_a_stop_aborts_is_told_stopped_once() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let run = fixture.runtime();
    let (listed, unlisted) = (fixture.make_own_file("listed.txt", b"12345").local_item_id, fixture.make_own_file("unlisted.txt", b"12").local_item_id);
    let mut ends = task_fixture.transfer_ends.subscribe();
    assert!(fixture.running_steps.begin(TaskFixture::running_step(listed, StepClass::Content, 2, 5)));
    task_fixture.publish_queue_status(true);
    let upload = task_fixture.upload_queue().uploads[0].clone();
    assert!(fixture.running_steps.begin(TaskFixture::running_step(unlisted, StepClass::Content, 0, 2)));

    task.abort_steps();
    assert!(!fixture.running_steps.has_running_step(listed) && !fixture.running_steps.has_running_step(unlisted), "both aborted");
    let told = TransferEnd { direction: Direction::Upload, id: upload.id, path: upload.path, outcome: k1drive_dbus::TransferOutcome::Stopped, reason: String::new() };
    assert_eq!(ends.try_recv().ok(), Some(told));
    assert!(ends.try_recv().is_err(), "the step never listed ends unsaid");
    // An outcome its task sent before the abort is settled with no running step: nothing more.
    let ended = EndedStep { step: SyncStep::Cloud(k1drive_tree::CloudStep::SendContent { item: fixture.versions_of(listed) }), outcome: StepOutcome::NotRun(StepObstacle::SendingStopped), plan_count_at_start: 0 };
    run.block_on(task.settle_steps(vec![ended]));
    assert!(ends.try_recv().is_err(), "told once");
}

#[test]
fn the_status_is_published_after_a_plan_and_after_a_settled_round_and_the_marks_once_the_step_is_ended() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let own = fixture.make_own_file("own.txt", b"12345").local_item_id;
    let listed = fixture.list_cloud_file("listed.txt", b"in OneDrive").local_item_id;
    let stop = CancellationToken::new();
    fixture.runtime().block_on(async {
        let running = tokio::spawn(Arc::clone(task).run(stop.clone()));
        // The first listing of this run has not ended: the plan is made and published, and nothing is sent.
        task_fixture.wait_for_state("the unsent file after the first plan", |snapshot| snapshot.upload_queue.pending_count == 1 && snapshot.upload_queue.pending_bytes == 5).await;
        assert_eq!(fixture.find_item(own).unwrap().cloud_item, None, "sending is held: the file is not sent");
        assert_eq!(task_fixture.unsent_counts.lock().unwrap().first(), Some(&1), "the unsent count of the plan's reading is told with every plan");
        // The listing ended: the file is sent, its step settled, and the round's status says nothing is unsent.
        fixture.sending_holds.set_listing_ended();
        task_fixture.wait_for_state("an empty queue after the settled round", |snapshot| snapshot.upload_queue.pending_count == 0 && snapshot.cycle.items_placed == 2).await;
        // And the plan made after that round tells that nothing is unsent.
        let mut told = task_fixture.last_unsent_count.subscribe();
        let told_nothing_unsent = tokio::time::timeout(Duration::from_secs(60), told.wait_for(|unsent| *unsent == Some(0))).await;
        assert!(told_nothing_unsent.is_ok_and(|told| told.is_ok()), "the task never told that nothing is unsent: {:?}", task_fixture.unsent_counts.lock().unwrap());
        stop.cancel();
        running.await.expect("the loop returns at the stop");
    });
    assert!(fixture.find_item(own).unwrap().cloud_item.is_some(), "the file was sent");
    assert!(fixture.find_item(listed).unwrap().local.is_some(), "the listed file is shown");
    assert_eq!(task_fixture.upload_queue(), UploadQueueStatus::default(), "a stopped sync shows no count of its own");
    assert_eq!(task_fixture.unsent_counts.lock().unwrap().last(), Some(&0));

    // The marks of the sent file were announced when its step towards the cloud began, while it ran, and when it was settled, once it ran no more.
    let marks_calls: Vec<MarksCall> = task_fixture.marks_calls.lock().unwrap().iter().filter(|(items, _)| items.contains(&own)).cloned().collect();
    assert_eq!(marks_calls.first(), Some(&(vec![own], true)), "at its start the step runs: {marks_calls:?}");
    assert_eq!(marks_calls.last(), Some(&(vec![own], false)), "at its settlement the step is ended: {marks_calls:?}");
    assert!(task_fixture.marks_calls.lock().unwrap().iter().all(|(items, _)| !items.contains(&listed)), "a step towards the folder changes no sync mark");
    // The step towards the folder that showed the listed file nudged the thumbnail filler.
    assert!(futures_util::FutureExt::now_or_never(task_fixture.after_folder_steps.notified()).is_some());
}

/// The round's three cases: a cause other than a finished step, or a settled step that changed
/// something, makes a plan; finished steps that changed nothing go on with the steps left, or
/// sleep with none — but make the next batch's plan when it is due, whatever steps are left.
#[test]
fn a_round_makes_a_plan_goes_on_or_sleeps_by_its_causes_its_steps_and_the_read_of_the_queue() {
    let finished: BTreeSet<WakeCause> = [WakeCause::StepFinished].into();
    let nothing = SettledSteps::default();
    let (changed, planned_meanwhile) = (SettledSteps { has_change: true, ..SettledSteps::default() }, SettledSteps { is_plan_made_since_start: true, ..SettledSteps::default() });
    let cases = [
        (BTreeSet::new(), &nothing, 0, false, RoundDecision::MakePlan),
        ([WakeCause::PinnedFileLanded].into(), &nothing, 5, false, RoundDecision::MakePlan),
        ([WakeCause::StepFinished, WakeCause::ListingPageWritten].into(), &nothing, 5, false, RoundDecision::MakePlan),
        (finished.clone(), &changed, 5, false, RoundDecision::MakePlan),
        (finished.clone(), &planned_meanwhile, 0, false, RoundDecision::MakePlan),
        (finished.clone(), &nothing, 5, false, RoundDecision::GoOnWithLastPlan),
        (finished.clone(), &nothing, 5, true, RoundDecision::MakePlan),
        (finished.clone(), &nothing, 0, false, RoundDecision::Sleep),
        (finished, &nothing, 0, true, RoundDecision::MakePlan),
    ];
    for (causes, settled, steps_left, is_next_batch_due, decision) in cases {
        assert_eq!(decide_round(&causes, settled, steps_left, is_next_batch_due), decision, "{causes:?} {settled:?} {steps_left} {is_next_batch_due}");
    }
}

#[test]
fn files_that_wait_for_space_are_looked_up_at_events_and_changes_and_not_at_landings_alone() {
    let changed = SettledSteps { has_change: true, ..SettledSteps::default() };
    let landed = SettledSteps { is_landings_alone: true, ..SettledSteps::default() };
    let finished: BTreeSet<WakeCause> = [WakeCause::StepFinished].into();
    assert!(!may_files_have_left_queue(&BTreeSet::new(), &SettledSteps::default()), "a time reached");
    assert!(!may_files_have_left_queue(&finished, &landed), "the next batch after landings");
    assert!(may_files_have_left_queue(&finished, &changed), "a step changed something: a file removed here for the cloud");
    assert!(may_files_have_left_queue(&[WakeCause::StepFinished, WakeCause::UserAnswered].into(), &landed), "a pin taken off meanwhile");
}

/// Pinned files read a hundred at a time, downloaded by the runners' stand-in, which lands each
/// at once: a plan per batch of the queue, not one per file, and every file lands.
#[test]
fn the_pinned_files_download_in_batches_of_the_queue_and_not_with_a_plan_each() {
    let (plans, batches) = download_pinned_files(&TaskFixture::new());
    assert!((batches..=batches + 3).contains(&plans), "{plans} plans for {batches} batches of the queue");
}

/// While the folder is read-only, the upload of a new file here is a step left that the hold
/// keeps from starting: the next batch of the queue does not wait for it, and the pinned files
/// download a plan per batch all the same.
#[test]
fn a_step_left_that_is_held_holds_no_batch_of_the_queue() {
    let task_fixture = TaskFixture::new();
    let mine = task_fixture.fixture.make_own_file("mine.txt", b"mine").local_item_id;
    task_fixture.fixture.sending_holds.set_folder_read_only(true);
    let (plans, batches) = download_pinned_files(&task_fixture);
    assert!((batches..=batches + 3).contains(&plans), "{plans} plans for {batches} batches of the queue");
    assert_eq!(task_fixture.task.parts.published_plan.find_answer(mine), Some(ItemAnswer::Planned(StepClass::Content)), "its upload was planned");
    assert!(task_fixture.fixture.find_item(mine).expect("shown").unsent_since.is_some(), "and kept from starting: the file is not sent");
}

/// A hundred pinned files of 9 or 10 bytes first in the queue, a read of it, and one of a byte
/// after them, with 5 bytes free beyond the reserve: no download of the first read fits, and the
/// reads go on past it to the small file, which lands; the hundred others are said to wait for
/// space, although the read that gave the small file its step had 99 of them.
#[test]
fn a_read_of_the_queue_whose_every_download_waits_for_space_holds_not_the_files_after_it() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let directory = fixture.show_cloud_directory("big");
    fixture.show_cloud_files("big", 100);
    let small = fixture.show_cloud_file("small.txt", b"s");
    for cloud_item in [directory.cloud_item.clone(), small.cloud_item.clone()] {
        let cloud_item = cloud_item.expect("bound");
        fixture.write_rows(move |store| store.set_pin(&cloud_item, true));
    }
    assert_eq!(task_fixture.state.get().transfers.pinned_queue.count, 101);
    *task_fixture.free_space.lock().unwrap() = Some(disk_space::count_reserve_bytes(10) + 5);
    fixture.sending_holds.set_listing_ended();
    let stop = CancellationToken::new();
    fixture.runtime().block_on(async {
        let running = tokio::spawn(Arc::clone(task).run(stop.clone()));
        task_fixture.wait_for_state("the small file landed", |snapshot| snapshot.transfers.pinned_queue.count == 100).await;
        assert_eq!(task_fixture.state.get().transfers.disk_space_shortage.map(|shortage| shortage.count), Some(100), "the others wait for space, read by two plans");
        stop.cancel();
        running.await.expect("the loop returns at the stop");
    });
    assert_eq!(fixture.find_item(small.local_item_id).expect("shown").content_presence, k1drive_tree::ContentPresence::OnDisk);
}

/// A hundred and one pinned files, none of which fits, by the runtime's clock, which passes the waits at
/// once: while the disk stays full a check of the space makes no plan and what is said stays,
/// and an event makes one plan and not a pass over the queue; a file unpinned is said no more; with space freed, the next check has every file land.
#[test]
fn a_check_of_the_space_makes_a_plan_only_when_a_download_that_waits_fits() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let directory = fixture.show_cloud_directory("big");
    fixture.show_cloud_files("big", 100);
    let alone = fixture.show_cloud_file("alone.txt", b"does not fit");
    let set_pin = |item: &k1drive_tree::Item, is_pinned: bool| {
        let cloud_item = item.cloud_item.clone().expect("bound");
        fixture.write_rows(move |store| store.set_pin(&cloud_item, is_pinned));
    };
    set_pin(&directory, true);
    set_pin(&alone, true);
    *task_fixture.free_space.lock().unwrap() = Some(disk_space::count_reserve_bytes(10) + 5);
    fixture.sending_holds.set_listing_ended();

    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().expect("a runtime");
    let stop = CancellationToken::new();
    let running = runtime.spawn(Arc::clone(task).run(stop.clone()));
    let wait_until = |what: &str, is_reached: &dyn Fn() -> bool| {
        let began = std::time::Instant::now();
        runtime.block_on(async {
            while !is_reached() {
                assert!(began.elapsed() < Duration::from_secs(60), "never {what}: {:?}", task_fixture.state.get().transfers);
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
    };
    let count_waiting = || task_fixture.state.get().transfers.disk_space_shortage.map(|shortage| shortage.count);
    let find_check = || crate::panic::lock(&task.space_waits).find_check();
    let pass_a_check = || {
        let due = find_check().expect("a download waits");
        fixture.now.store(due, Ordering::SeqCst);
        wait_until("checked", &|| find_check() != Some(due));
    };

    wait_until("said of all", &|| count_waiting() == Some(101));
    pass_a_check();
    let plans = task.plan_count.load(Ordering::SeqCst);
    pass_a_check();
    assert_eq!((task.plan_count.load(Ordering::SeqCst), count_waiting()), (plans, Some(101)), "the disk is full still");

    fixture.sync_plan_wake.wake(WakeCause::ListingEnded);
    wait_until("planned for the event", &|| task.plan_count.load(Ordering::SeqCst) > plans);
    pass_a_check();
    assert_eq!((task.plan_count.load(Ordering::SeqCst), count_waiting()), (plans + 1, Some(101)), "one plan, and no pass over a queue that waits whole");

    set_pin(&alone, false);
    fixture.sync_plan_wake.wake(WakeCause::UserAnswered);
    wait_until("let go of the unpinned file", &|| count_waiting() == Some(100));

    *task_fixture.free_space.lock().unwrap() = Some(u64::MAX);
    pass_a_check();
    wait_until("landed", &|| task_fixture.state.get().transfers.pinned_queue.count == 0);
    assert_eq!(count_waiting(), None);
    stop.cancel();
    runtime.block_on(running).expect("the loop returns at the stop");
}

/// Pins a directory of 600 files in the cloud and runs the loop until each of them landed:
/// how many plans it made, and how many batches of the queue the files are.
fn download_pinned_files(task_fixture: &TaskFixture) -> (u64, u64) {
    const FILES: usize = 600;
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let directory = fixture.show_cloud_directory("kept");
    fixture.show_cloud_files("kept", FILES);
    let cloud_item = directory.cloud_item.clone().expect("bound");
    fixture.write_rows(move |store| store.set_pin(&cloud_item, true));
    assert_eq!(task_fixture.state.get().transfers.pinned_queue.count, FILES as u64);
    fixture.sending_holds.set_listing_ended();
    let stop = CancellationToken::new();
    fixture.runtime().block_on(async {
        let running = tokio::spawn(Arc::clone(task).run(stop.clone()));
        task_fixture.wait_for_state("every pinned file landed", |snapshot| snapshot.transfers.pinned_queue.count == 0).await;
        stop.cancel();
        running.await.expect("the loop returns at the stop");
    });
    (task.plan_count.load(Ordering::SeqCst), FILES as u64 / 100)
}

/// A new file here whose name a pinned file being downloaded holds in OneDrive (`a.txt`,
/// `A.TXT`) waits for that file, and the plan made once its step ended decides it: that landing
/// makes a plan, where another landing alone makes none.
#[test]
fn a_landing_another_item_waits_for_makes_a_plan() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let held = fixture.show_cloud_file("a.txt", b"theirs");
    let alone = fixture.show_cloud_file("b.txt", b"theirs too");
    for file in [&held, &alone] {
        let cloud_item = file.cloud_item.clone().expect("bound");
        fixture.write_rows(move |store| store.set_pin(&cloud_item, true));
        assert!(fixture.running_steps.begin(TaskFixture::running_step(file.local_item_id, StepClass::Download, 0, 6)));
    }
    let claimant = fixture.make_own_file("A.TXT", b"mine").local_item_id;
    fixture.sending_holds.set_listing_ended();
    let run = fixture.runtime();
    run.block_on(async {
        let round = task.make_plan(task.gather_daemon_facts(None)).await.expect("the store is read");
        task.publish_round(&round, None).await;
    });
    task.plan_count.fetch_add(1, Ordering::SeqCst);
    assert_eq!(task.parts.published_plan.find_answer(claimant), Some(ItemAnswer::Waiting(WaitReason::AnotherItem(held.local_item_id))), "it waits for the file that holds its name");

    let landed = |file: &k1drive_tree::Item| {
        fixture.write_rows({
            let id = file.local_item_id;
            move |store| store.item_store().set_content_presence(id, k1drive_tree::ContentPresence::OnDisk)
        });
        let ended = EndedStep { step: SyncStep::Folder(FolderStep::DownloadContent { item: ItemVersions::of(file) }), outcome: StepOutcome::Written { events: Vec::new() }, plan_count_at_start: 0 };
        run.block_on(task.settle_steps(vec![ended]))
    };
    assert_eq!(landed(&alone), SettledSteps { is_landings_alone: true, ..SettledSteps::default() }, "a landing alone: no plan for it");
    assert!(landed(&held).is_plan_made_since_start, "the claimant is decided by the plan made once the step ended");
}

/// A file whose new version in OneDrive a listing wrote after the file's landing and before its
/// step ended — the plan made for that listing gave it no step, its download running —: its
/// landing makes a plan, which gives it its step, where another landing alone makes none.
#[test]
fn a_landing_of_a_file_changed_since_makes_a_plan() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let [changed, alone] = ["c.txt", "d.txt"].map(|name| fixture.show_cloud_file(name, b"theirs"));
    fixture.sending_holds.set_listing_ended();
    let run = fixture.runtime();
    let land = |file: &k1drive_tree::Item| {
        let id = file.local_item_id;
        fixture.write_rows(move |store| store.item_store().set_content_presence(id, k1drive_tree::ContentPresence::OnDisk));
        EndedStep { step: SyncStep::Folder(FolderStep::DownloadContent { item: ItemVersions::of(file) }), outcome: StepOutcome::Written { events: Vec::new() }, plan_count_at_start: 0 }
    };
    let ended = land(&changed);
    fixture.list_cloud_file("c.txt", b"changed in OneDrive");
    let settled = run.block_on(task.settle_steps(vec![ended]));
    assert!(settled.has_change && !settled.is_landings_alone, "a version written since its landing: a plan is made, {settled:?}");
    let ended = land(&alone);
    assert_eq!(run.block_on(task.settle_steps(vec![ended])), SettledSteps { is_landings_alone: true, ..SettledSteps::default() }, "a landing alone: no plan for it");
}

fn event(fixture: &ItemFixture, kind: ActivityKind, path: &str) -> ActivityRow {
    ActivityRow { at: 1_700_000_000, kind, path: fixture.disk_path(path).display().to_string(), detail: String::new() }
}

#[test]
fn what_a_settlement_wrote_is_announced_and_the_conflicts_counted_again_unless_the_loop_is_stopping() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let run = fixture.runtime();
    let activity = Arc::clone(&task.parts.activity);
    activity.attach(fixture.store.clone(), &fixture.folder());
    let mut announced = activity.subscribe();
    // A conflict on record whose copy is there; the count on the bus is as it was at the attach.
    let add_conflict = |name: &str| {
        fixture.write_disk_file(name, b"the copy");
        let row = ConflictRow { at: 1_700_000_000, original: fixture.disk_path("report.txt").display().to_string(), kept_copy: fixture.disk_path(name).display().to_string() };
        fixture.write_rows(move |store| store.add_conflicts(&[row]));
    };
    add_conflict("report (copy 1).txt");
    let conflict_count = || task_fixture.state.get().local.conflict_count;
    assert_eq!(conflict_count(), 0);

    // No conflict among what was written: every event is announced, in the order written, and nothing is counted.
    let (uploaded, moved) = (event(fixture, ActivityKind::Uploaded, "a.txt"), event(fixture, ActivityKind::CloudMoved, "b.txt"));
    run.block_on(task.announce_settled_steps(&[], &[uploaded.clone(), moved.clone()]));
    assert_eq!([announced.try_recv().ok(), announced.try_recv().ok(), announced.try_recv().ok()], [Some(uploaded), Some(moved), None]);
    assert_eq!(conflict_count(), 0);
    assert!(futures_util::FutureExt::now_or_never(task_fixture.after_folder_steps.notified()).is_none() && task_fixture.marks_calls.lock().unwrap().is_empty(), "no step was settled: no mark, no nudge");

    // A conflict was written: `Conflicts.Count` says it when the call returns.
    let conflict = ActivityRow { detail: fixture.disk_path("report (copy 1).txt").display().to_string(), ..event(fixture, ActivityKind::Conflict, "report.txt") };
    run.block_on(task.announce_settled_steps(&[], &[conflict.clone()]));
    assert_eq!((announced.try_recv().ok(), conflict_count()), (Some(conflict.clone()), 1));

    // Once the loop is stopping the event is still announced, and the count is not asked: nothing waits for the disk at a stop.
    add_conflict("report (copy 2).txt");
    fixture.sending_holds.set_stopping();
    run.block_on(task.announce_settled_steps(&[], &[conflict.clone()]));
    assert_eq!((announced.try_recv().ok(), conflict_count()), (Some(conflict), 1));
}

/// `Folder.Refresh()` on a running sync: the task it wakes is the one that reads the quota,
/// once; a quota somebody else read and applied is not read again.
#[test]
fn a_refresh_reads_the_quota_once_and_a_quota_read_by_another_is_not_read_again() {
    let task_fixture = TaskFixture::new();
    let (task, stop) = (Arc::clone(&task_fixture.task), CancellationToken::new());
    task_fixture.fixture.runtime().block_on(async {
        task.apply_wake_causes(&[WakeCause::QuotaRead, WakeCause::StepFinished].into(), &stop).await;
        assert_eq!(task_fixture.quota_read_count.load(Ordering::SeqCst), 0);
        task.apply_wake_causes(&[WakeCause::RefreshAsked].into(), &stop).await;
        assert_eq!(task_fixture.quota_read_count.load(Ordering::SeqCst), 1);
    });
}

/// A change the cloud refused as not allowed (`403`) is kept back through every wake but a
/// refresh: the refresh forgets the refusal, and the next plan sends the change again.
#[test]
fn a_refresh_forgets_what_was_not_allowed_and_another_wake_keeps_it() {
    use k1drive_tree::{FactStanding, Refusal, RefusedVersion};
    let task_fixture = TaskFixture::new();
    let (fixture, task, stop) = (&task_fixture.fixture, Arc::clone(&task_fixture.task), CancellationToken::new());
    let file = fixture.make_own_file("view-only.txt", b"mine");
    let (id, stamp, local) = (file.local_item_id, file.unsent_since, file.local.clone().expect("shown"));
    fixture.write_rows(move |store| {
        let refusal = Refusal { reason: Reason::Forbidden, version: RefusedVersion::Shown(local) };
        assert_eq!(store.step_memory().remember_refusal(id, stamp, &refusal)?, FactStanding::StillSaid);
        Ok(())
    });
    let other_causes = [
        WakeCause::LocalVersionWritten,
        WakeCause::ListingPageWritten,
        WakeCause::ListingEnded,
        WakeCause::StepFinished,
        WakeCause::UserAnswered,
        WakeCause::QuotaRead,
        WakeCause::SendingHoldChanged,
        WakeCause::RequestRecordSettled,
        WakeCause::NextCleaningTryChanged,
        WakeCause::PinnedFileLanded,
    ];
    fixture.runtime().block_on(async {
        // What the next plan has of the file: whether its step is planned, and what it waits for.
        let plan_file = async || {
            let round = task.make_plan(task.gather_daemon_facts(None)).await.expect("the store is read");
            let wait = round.plan.waits.iter().find(|wait| wait.item == id).map(|wait| wait.reason.clone());
            (round.plan.steps.iter().any(|step| step.local_item_id() == id), wait)
        };
        assert_eq!(plan_file().await, (false, Some(WaitReason::User(Reason::Forbidden))), "the refusal is remembered");

        task.apply_wake_causes(&other_causes.into(), &stop).await;
        assert_eq!(plan_file().await, (false, Some(WaitReason::User(Reason::Forbidden))), "no other cause forgets it");

        task.apply_wake_causes(&[WakeCause::RefreshAsked].into(), &stop).await;
        assert_eq!(plan_file().await, (true, None), "the change is sent again");
    });
}

/// The download of a pinned file of `size` bytes, of the item `number`.
fn download_step(number: i64, size: u64) -> SyncStep {
    use k1drive_tree::{ContentPresence, ContentVersion, DriveId, ItemPlace, ItemVersion, ItemVersions, CloudItemId, CloudItemReference};
    let place = ItemPlace { parent_local_item_id: LocalItemId::new(1), name: format!("file{number}").into() };
    let content = ContentVersion::Hashed { size, mtime: 0, mtime_nsec: 0, hash: Some("h".into()), content_tag: None };
    let version = ItemVersion { place: Some(place.clone()), content: Some(content.clone()) };
    SyncStep::Folder(FolderStep::DownloadContent {
        item: ItemVersions {
            local_item_id: LocalItemId::new(number),
            cloud_item: Some(CloudItemReference { drive_id: DriveId::new("d1").unwrap(), item_id: CloudItemId::new(format!("I{number}")) }),
            local: Some(version.clone()),
            cloud: Some(version),
            cloud_item_tag: Some("e1".into()),
            synced_place: Some(place),
            synced_content: Some(content),
            content_presence: ContentPresence::NotOnDisk,
            unsent_since: None,
        },
    })
}

/// 12 GiB free and 10 kept: of the downloads of a plan the ones that fit in the two
/// beyond are left to start, the others are held and said as a trouble of the folder;
/// a download that runs takes its size of the two; with space again nothing is held
/// and nothing said.
#[test]
fn a_download_that_would_not_leave_the_free_space_kept_is_held_and_said() {
    const GB: u64 = 1 << 30;
    let task_fixture = TaskFixture::new();
    let task = &task_fixture.task;
    let planned = || vec![download_step(5, GB), download_step(6, 5 * GB), download_step(7, GB)];
    let ids = |steps: &[SyncStep]| steps.iter().map(SyncStep::local_item_id).collect::<Vec<_>>();
    let id = LocalItemId::new;

    let choice = task.hold_downloads_for_space(planned(), &[]);
    assert_eq!((ids(&choice.steps), ids(&choice.held), choice.is_every_download_held), (vec![id(5), id(6), id(7)], vec![], false), "plenty is free");
    assert_eq!(task_fixture.state.get().transfers.disk_space_shortage, None);

    *task_fixture.free_space.lock().unwrap() = Some(12 * GB);
    let choice = task.hold_downloads_for_space(planned(), &[]);
    assert_eq!((ids(&choice.steps), ids(&choice.held), choice.is_every_download_held), (vec![id(5), id(7)], vec![id(6)], false));
    let snapshot = task_fixture.state.get();
    assert_eq!(snapshot.transfers.disk_space_shortage, Some(DiskSpaceShortage { count: 1, bytes: 5 * GB, free_space: 12 * GB, reserve: 10 * GB }));
    let (trouble, _) = crate::status::snapshot::running_trouble(&snapshot).expect("a trouble of the folder");
    assert_eq!(trouble, "1 file kept on this device waits for disk space: 5.0 GiB to download, 12.0 GiB free, 10 GiB stay free");

    let running = [TaskFixture::running_step(LocalItemId::new(5), StepClass::Download, 0, GB)];
    let choice = task.hold_downloads_for_space(planned(), &running);
    assert_eq!((ids(&choice.steps), ids(&choice.held)), (vec![id(5), id(7)], vec![id(6)]), "the one that runs is not asked, and the last still fits beside it");
    let running = [TaskFixture::running_step(LocalItemId::new(9), StepClass::Download, 0, 2 * GB)];
    let choice = task.hold_downloads_for_space(planned(), &running);
    assert_eq!((ids(&choice.held), choice.is_every_download_held), (vec![id(5), id(6), id(7)], true), "a download that runs takes the two");

    *task_fixture.free_space.lock().unwrap() = Some(40 * GB);
    let choice = task.hold_downloads_for_space(planned(), &[]);
    assert_eq!(ids(&choice.held), Vec::new());
    assert_eq!(task_fixture.state.get().transfers.disk_space_shortage, None);
}

/// Settles steps that took the cloud's content, as the loop does when they ended.
#[test]
fn a_file_the_cloud_rewrote_is_downloaded_after_its_content_was_taken_and_no_other() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let files = ["a.docx", "b.docx", "c.docx", "d.docx"].map(|name| ItemVersions::of(&fixture.show_cloud_file(name, b"12345")));
    let [rewritten, changed_in_cloud, not_taken, without_space] = files.each_ref().map(|item| item.local_item_id);
    for item in [rewritten, not_taken, without_space] {
        task.parts.rewritten_files.note_sent(item, true);
    }
    let settle = |item: &ItemVersions, outcome: StepOutcome| {
        let ended = EndedStep { step: SyncStep::Folder(FolderStep::TakeCloudContent { item: item.clone() }), outcome, plan_count_at_start: 0 };
        fixture.runtime().block_on(task.settle_steps(vec![ended]));
    };
    let written = || StepOutcome::Written { events: Vec::new() };
    settle(&files[0], written());
    settle(&files[1], written());
    settle(&files[2], StepOutcome::NotRun(StepObstacle::OpenForWriting));
    assert_eq!(*task_fixture.files_downloaded.lock().unwrap(), vec![rewritten], "not one the cloud changed ({changed_in_cloud}), nor one whose content was not taken");
    settle(&files[2], written());
    assert_eq!(*task_fixture.files_downloaded.lock().unwrap(), vec![rewritten, not_taken], "once its content is taken");

    *task_fixture.free_space.lock().unwrap() = Some(1);
    settle(&files[3], written());
    assert_eq!(*task_fixture.files_downloaded.lock().unwrap(), vec![rewritten, not_taken], "{without_space} would not leave the space kept free");
}

/// Moves `file_count` files through `pool` as the plan's task has its downloads run: as
/// many at once as `decide_step_limits` allows for the pool's size at the time, each
/// waiting for its slot, taking its time (each file another, by the runtime's clock, as
/// files of many sizes do), succeeding and letting the slot go.
async fn download_files(pool: &Arc<TransferPool>, file_count: usize) {
    let mut left = file_count;
    let mut running = tokio::task::JoinSet::new();
    while left > 0 || !running.is_empty() {
        while left > 0 && running.len() < step_choice::decide_step_limits(pool.size()).download {
            left -= 1;
            let pool = Arc::clone(pool);
            running.spawn(async move {
                let mut slot = pool.acquire(k1drive_cloud::transfer_pool::Class::Download).await;
                tokio::time::sleep(Duration::from_millis(50 + (left as u64 * 37) % 100)).await;
                slot.succeeded();
            });
        }
        // A round of the plan: every download that ended is taken off before the next
        // ones are started.
        running.join_next().await;
        while running.try_join_next().is_some() {}
    }
}

/// With more files to download than the pool has slots, and no throttle, the pool grows
/// to its ceiling: the steps started beyond the slots wait at the pool, which is how it
/// learns of them. With no more files than slots it stays as it started.
#[tokio::test(start_paused = true)]
async fn the_pool_reaches_its_ceiling_while_there_is_work_beyond_its_slots_and_not_without() {
    use k1drive_cloud::transfer_pool::{DEFAULT_CEILING, START};
    let pool = TransferPool::new(DEFAULT_CEILING);
    download_files(&pool, 1329).await;
    assert_eq!(pool.size(), DEFAULT_CEILING);

    let pool = TransferPool::new(DEFAULT_CEILING);
    for _ in 0..10 {
        download_files(&pool, START).await;
    }
    assert_eq!(pool.size(), START, "nothing ever waited for a slot");
}

/// An item the plan answers more than once has the last answer: a fault over an
/// exclusion, an exclusion over a wait, a wait over a step; one with a step alone has its
/// step's class.
#[test]
fn an_item_the_plan_answers_more_than_once_has_its_fault_then_its_exclusion_then_its_wait() {
    let fixture = ItemFixture::new();
    let [stepped, waited, excluded, faulted] = ["a", "b", "c", "d"].map(|name| fixture.make_own_file(name, b"x").local_item_id);
    let step = |item| SyncStep::Cloud(k1drive_tree::CloudStep::SendContent { item: fixture.versions_of(item) });
    let wait = |item| k1drive_tree::ItemWait { item, reason: WaitReason::RunningStep };
    let exclusion = |item| k1drive_tree::ItemExclusion { item, reason: k1drive_tree::ExclusionReason::NameIgnored };
    let fault = k1drive_tree::PlanFault::RowAgainstRules(faulted);
    let plan = SyncPlan {
        steps: vec![step(stepped), step(waited), step(excluded), step(faulted)],
        waits: vec![wait(waited), wait(excluded), wait(faulted)],
        exclusions: vec![exclusion(excluded), exclusion(faulted)],
        faults: vec![fault.clone()],
    };
    let answers = BTreeMap::from([
        (stepped, ItemAnswer::Planned(StepClass::Content)),
        (waited, ItemAnswer::Waiting(WaitReason::RunningStep)),
        (excluded, ItemAnswer::Excluded(k1drive_tree::ExclusionReason::NameIgnored)),
        (faulted, ItemAnswer::Fault(fault)),
    ]);
    assert_eq!(describe_plan_answers(&plan), answers);
}

/// A round that makes a plan first gives up the downloads of the files no pin holds any
/// more; the download of a pinned file goes on.
#[test]
fn the_download_of_a_file_no_pin_holds_is_given_up_and_that_of_a_pinned_one_goes_on() {
    let task_fixture = TaskFixture::new();
    let (fixture, task) = (&task_fixture.fixture, &task_fixture.task);
    let directory = fixture.show_cloud_directory("kept");
    let pinned = fixture.show_cloud_file("kept/a.txt", b"theirs").local_item_id;
    let unpinned = fixture.show_cloud_file("b.txt", b"theirs too").local_item_id;
    let cloud_item = directory.cloud_item.clone().expect("bound");
    fixture.write_rows(move |store| store.set_pin(&cloud_item, true));
    for item in [pinned, unpinned] {
        assert!(fixture.running_steps.begin(TaskFixture::running_step(item, StepClass::Download, 0, 6)));
    }
    let withdrawal = |item| *fixture.running_steps.watch_withdrawal(item).expect("its step runs").borrow();
    fixture.runtime().block_on(task.give_up_unpinned_downloads());
    assert_eq!((withdrawal(unpinned), withdrawal(pinned)), (Some(WithdrawalCause::PinTakenOff), None));
}
