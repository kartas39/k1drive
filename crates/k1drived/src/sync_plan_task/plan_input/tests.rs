//! What a plan is made from, over the mount's fixture: the store's rows read through the
//! plan's own closure.

use k1drive_tree::{CloudChange, CloudContent, CloudItemKind, CloudItemState, CloudStep, FactStanding, Placement, Refusal, RefusedVersion, SkipReason, SyncStep, TemporaryName};

use super::*;
use k1drive_cloud::DriveKind;
use k1drive_tree::CloudFileSystem;
use crate::mount::item_fixture::{ItemFixture, START_TIME};

pub(crate) fn facts() -> DaemonFacts {
    DaemonFacts {
        items_with_running_step: BTreeSet::new(),
        destinations_of_running_steps: Vec::new(),
        is_cloud_full: false,
        now: START_TIME + 1_000,
        left_by_start_up_check: BTreeSet::new(),
        local_step_tries: LocalStepTries::default(),
        pinned_files_from: None,
        shared_folder_holds: BTreeMap::new(),
        settings: PlanSettings { computer_name: "here".into(), quiet_time: 0, items_read_at_once: 100 },
    }
}

fn plan(fixture: &ItemFixture, facts: DaemonFacts) -> PlannedRound {
    fixture.read_rows(move |items| plan_round(items, &facts, &CloudDrives::new(crate::fake_onedrive::unreached_drive())))
}

/// The cloud refuses `item` for good as it is.
fn refuse_for_good(fixture: &ItemFixture, item: &Item) {
    let (id, stamp, local) = (item.local_item_id, item.unsent_since, item.local.clone().expect("shown"));
    fixture.write_rows(move |store| {
        let refusal = Refusal { reason: Reason::Forbidden, version: RefusedVersion::Shown(local) };
        assert_eq!(store.step_memory().remember_refusal(id, stamp, &refusal)?, FactStanding::StillSaid);
        Ok(())
    });
}

#[test]
fn the_unsent_that_will_not_be_sent_by_themselves_are_the_refused_for_good_those_the_check_left_and_what_waits_for_them() {
    let fixture = ItemFixture::new();
    let sent = fixture.make_own_file("sent.txt", b"1");
    let refused = fixture.make_own_directory("refused");
    let in_refused = fixture.make_own_file("refused/in.txt", b"2");
    let left = fixture.make_own_file("left.txt", b"3");
    refuse_for_good(&fixture, &refused);

    let round = plan(&fixture, DaemonFacts { left_by_start_up_check: [left.local_item_id].into(), ..facts() });
    let wait_of = |item: LocalItemId| round.plan.waits.iter().find(|wait| wait.item == item).map(|wait| wait.reason.clone());
    assert_eq!(wait_of(refused.local_item_id), Some(WaitReason::User(Reason::Forbidden)));
    assert_eq!(wait_of(in_refused.local_item_id), Some(WaitReason::AnotherItem(refused.local_item_id)));
    assert_eq!(wait_of(left.local_item_id), Some(WaitReason::StartUpCheck));
    assert_eq!(wait_of(sent.local_item_id), None);
    assert_eq!(count_unsent_not_to_send(&round.input, &round.plan, &round.memories), 3);
    assert_eq!(round.unsent_to_send_count, 1, "of the four unsent, one will be sent");

    // A wait for the user that the item's own change ends, and a wait for a time, are of what will be sent.
    let mut waits_only = round.plan.clone();
    waits_only.waits = vec![
        k1drive_tree::ItemWait { item: sent.local_item_id, reason: WaitReason::User(Reason::OpenForWriting) },
        k1drive_tree::ItemWait { item: left.local_item_id, reason: WaitReason::Time { until: START_TIME + 2_000, reason: Reason::Network } },
    ];
    assert_eq!(count_unsent_not_to_send(&round.input, &waits_only, &round.memories), 0);
}

/// The owner's rule for a kept wish for read-only: it waits for what will be sent, and
/// never for what will not be sent by itself.
#[test]
fn the_count_the_account_waits_for_leaves_out_what_will_not_be_sent_by_itself() {
    let fixture = ItemFixture::new();
    let refused = fixture.make_own_file("refused.txt", b"1");
    let left = fixture.make_own_file("left.txt", b"2");
    assert_eq!(plan(&fixture, facts()).unsent_to_send_count, 2);
    refuse_for_good(&fixture, &refused);
    assert_eq!(plan(&fixture, facts()).unsent_to_send_count, 1);
    let round = plan(&fixture, DaemonFacts { left_by_start_up_check: [left.local_item_id].into(), ..facts() });
    assert_eq!(round.unsent_to_send_count, 0, "nothing is left that a switch to read-only would wait for");
    assert_eq!(fixture.read_rows(|items| items.count_unsent()).count, 2, "every unsent change is counted for the warning before a Forget");
}

/// A name the cloud cannot hold is sent once the person renames the file, and a removal in a
/// shared folder once they answer: neither by itself, and nothing that waits for one of them. Nor
/// is a change in a shared folder that its owner, or a consent, keeps from being sent.
/// What a program holds open and what a full cloud holds back go up by themselves.
#[test]
fn a_name_the_cloud_refuses_and_a_removal_not_answered_for_are_not_waited_for() {
    let fixture = ItemFixture::new();
    fixture.make_own_file("12:30.txt", b"1");
    fixture.make_own_directory("a:b");
    fixture.make_own_file("a:b/in.txt", b"2");
    assert_eq!(plan(&fixture, facts()).unsent_to_send_count, 0, "refused by its name, and in a directory refused by its name");
    let sent = fixture.make_own_file("sent.txt", b"3");
    let round = plan(&fixture, facts());
    assert_eq!(round.unsent_to_send_count, 1);

    let count_with = |reason: Reason| {
        let mut plan = round.plan.clone();
        plan.waits = vec![k1drive_tree::ItemWait { item: sent.local_item_id, reason: WaitReason::User(reason) }];
        count_unsent_not_to_send(&round.input, &plan, &round.memories)
    };
    let not_by_itself = [
        Reason::NameCharacters, Reason::NameSpaces, Reason::NameReserved, Reason::NameNotUtf8, Reason::TooLarge, Reason::Forbidden, Reason::Refused(None),
        Reason::SharedReadOnly, Reason::NotGranted, Reason::Parent, Reason::RemovalNotConfirmed, Reason::Other("another build's".into()),
    ];
    for reason in not_by_itself {
        assert_eq!(count_with(reason.clone()), 1, "{reason:?}");
    }
    for by_itself in [Reason::OpenForWriting, Reason::WaitingForSpace, Reason::TooBig(Some((2, 1))), Reason::BeingChecked] {
        assert_eq!(count_with(by_itself.clone()), 0, "{by_itself:?}");
    }
}

// -- an exchange of names cut short, through the daemon's placement of what is listed

/// The plans made until one has no step, each with its steps run by the fixture's stand-in.
fn run_until_nothing_is_left(fixture: &ItemFixture) {
    let runners = fixture.step_runners_stand_in();
    for _ in 0..12 {
        let round = plan(fixture, facts());
        assert!(round.plan.faults.is_empty(), "{:?}", round.plan.faults);
        if round.plan.steps.is_empty() {
            return;
        }
        for step in round.plan.steps {
            fixture.runtime().block_on((runners.run_step)(step));
        }
    }
    panic!("the plans do not end");
}

/// `mv a t; mv b a; mv t b`, and the plan sends one of the two to its temporary name. That
/// request alone goes through: the steps keep the name before it leaves, as the daemon
/// does, and its commit is written. Then a listing names the item there, which the
/// fixture puts through the daemon's placement. The item sent so.
fn cut_exchange_short(fixture: &ItemFixture, a: &str, b: &str) -> LocalItemId {
    let (first, second) = (fixture.find_item_at(a).unwrap().local_item_id, fixture.find_item_at(b).unwrap().local_item_id);
    fixture.move_here(first, "t");
    fixture.move_here(second, a);
    fixture.move_here(first, b);
    let is_through_temporary_name = |step: &SyncStep| matches!(step, SyncStep::Cloud(CloudStep::SendMove { name, .. }) if name.as_encoded_bytes().starts_with(b".k1drive-swap-"));
    let step = plan(fixture, facts()).plan.steps.into_iter().find(is_through_temporary_name).expect("one goes through its temporary name");
    let SyncStep::Cloud(CloudStep::SendMove { item, name, .. }) = step.clone() else { unreachable!() };
    let (through, temporary_name) = (item.local_item_id, TemporaryName { name: name.clone(), toward: item.local.clone().unwrap().place.unwrap() });
    fixture.write_rows(move |store| store.step_memory().remember_temporary_name(through, &temporary_name));
    fixture.runtime().block_on((fixture.step_runners_stand_in().run_step)(step));
    // The cloud's id is that of the path the item was first listed at.
    fixture.list_cloud_move(if through == first { a } else { b }, name.to_str().unwrap());
    through
}

/// Nobody removes anything, for two files and for two directories with a file in each. The
/// item under its temporary name stays in the folder, and the exchange goes on.
///
/// End: the names are exchanged on both sides, the copies are on disk still, and nothing is
/// in Can't Be Shown.
#[test]
fn an_exchange_of_names_cut_short_and_listed_ends_with_the_names_exchanged_and_nothing_left_out() {
    for is_directory in [false, true] {
        let fixture = ItemFixture::new();
        for name in ["a", "b"] {
            let file = if is_directory {
                fixture.show_cloud_directory(name);
                fixture.show_cloud_file(&format!("{name}/in.txt"), name.as_bytes())
            } else {
                fixture.show_cloud_file(name, name.as_bytes())
            };
            fixture.land_copy(file.local_item_id, name.as_bytes());
        }
        let (a, b) = (fixture.find_item_at("a").unwrap().local_item_id, fixture.find_item_at("b").unwrap().local_item_id);
        cut_exchange_short(&fixture, "a", "b");
        let listed = fixture.list_items().into_iter().find(|row| row.cloud.as_ref().and_then(|cloud| cloud.place.as_ref()).is_some_and(|place| place.name.as_encoded_bytes().starts_with(b".k1drive-swap-"))).expect("listed under its temporary name");
        assert_eq!(listed.placement, Placement::Placed, "a temporary name this folder gave is no reserved name");

        run_until_nothing_is_left(&fixture);
        for (item, name, content) in [(a, "b", b"a"), (b, "a", b"b")] {
            let row = fixture.find_item(item).unwrap();
            let at = |version: &Option<k1drive_tree::ItemVersion>| version.as_ref().and_then(|version| version.place.as_ref()).map(|place| place.name.to_string_lossy().into_owned());
            assert_eq!((at(&row.local), at(&row.cloud), row.unsent_since), (Some(name.to_owned()), Some(name.to_owned()), None), "directory {is_directory}");
            let copy = if is_directory { format!("{name}/in.txt") } else { name.to_owned() };
            assert_eq!(fixture.read_disk_file(&copy).as_deref(), Some(&content[..]), "directory {is_directory}: the copy of {copy}");
        }
        assert!(fixture.read_rows(|items| items.list_items_not_shown(None, 10)).is_empty(), "directory {is_directory}");
        fixture.assert_rows_and_disk_agree();
    }
}

/// The file under its temporary name is removed here and changed elsewhere: it comes back
/// at the name it was on its way to, and the cloud gets that name after it.
#[test]
fn a_file_of_a_cut_exchange_removed_here_and_changed_elsewhere_comes_back_at_its_name() {
    let fixture = ItemFixture::new();
    fixture.show_cloud_file("a", b"a");
    fixture.show_cloud_file("b", b"b");
    let through = cut_exchange_short(&fixture, "a", "b");
    let toward = fixture.read_rows(move |items| items.find_item_memory(through)).temporary_name.expect("the name is kept").toward;
    fixture.remove_here(through);
    let row = fixture.find_item(through).unwrap();
    let name = row.cloud.clone().unwrap().place.unwrap().name.to_str().unwrap().to_owned();
    let content = CloudContent { size: Some(5), mtime: START_TIME, hash: Some("other".into()), content_tag: Some("c-other".into()), mime: None };
    let changed = CloudItemState { item: row.cloud_item.clone().unwrap(), parent: Some(ItemFixture::cloud_reference_of("")), name, kind: CloudItemKind::File, content: Some(content), item_tag: Some("e-other".into()), placement: Placement::Placed, child_count: None, created_at: None, web_link_extension: None, shortcut_target: None };
    fixture.write_listing(vec![CloudChange::Present(changed)]);

    run_until_nothing_is_left(&fixture);
    let row = fixture.find_item(through).unwrap();
    let at = |version: &Option<k1drive_tree::ItemVersion>| version.as_ref().and_then(|version| version.place.clone());
    assert_eq!((at(&row.local), at(&row.cloud), row.unsent_since), (Some(toward.clone()), Some(toward), None));
    assert!(fixture.read_rows(|items| items.list_items_not_shown(None, 10)).is_empty());
}

/// A name the folder keeps for itself that it did not give: another computer's, or an
/// earlier store's of this one. Nothing is kept of it, so the item stays out of the
/// folder, in Can't Be Shown.
#[test]
fn a_reserved_name_this_folder_did_not_give_stays_in_cant_be_shown() {
    let fixture = ItemFixture::new();
    let listed = fixture.list_cloud_file(".k1drive-swap-77", b"theirs");
    assert_eq!(listed.placement, Placement::Skipped(SkipReason::ReservedName));
    run_until_nothing_is_left(&fixture);
    assert!(fixture.find_item(listed.local_item_id).unwrap().local.is_none());
    let not_shown = fixture.read_rows(|items| items.list_items_not_shown(None, 10));
    assert_eq!(not_shown.iter().map(|item| (item.item.local_item_id, item.reason)).collect::<Vec<_>>(), [(listed.local_item_id, SkipReason::ReservedName)]);
}

/// Graph refuses `Forms` at a library's top, where its own pages are (#70): the folder's own top, or
/// the directory a shortcut shows a whole library at. One to a folder in a library shows no top.
#[tokio::test]
async fn a_library_refuses_the_name_of_its_own_pages_in_its_root_alone() {
    let graph = crate::fake_onedrive::FakeGraph::start().await;
    let refusal = |drives: &CloudDrives, shared: &[CloudFileSystem], parent: i64, file_system: i64| {
        let place = ItemPlace { parent_local_item_id: LocalItemId::new(parent), name: "Forms".into() };
        find_name_refusal(drives, &CloudFileSystems::new(shared.to_vec()), &place, CloudFileSystemId::new(file_system))
    };
    let root = LocalItemId::ROOT.as_i64();
    assert_eq!(refusal(&CloudDrives::new(graph.drive()), &[], root, 1), None);
    let library = CloudDrives::new(graph.library());
    assert_eq!(refusal(&library, &[], root, 1), Some(Reason::NameReserved));
    assert_eq!(refusal(&library, &[], 77, 1), None);

    let drives = CloudDrives::of_connection(&graph.connection());
    let shared = |id: i64, drive: &str, shown_at: i64, is_drive_root: bool| {
        let folder = CloudItemReference { drive_id: k1drive_tree::DriveId::new(drive).unwrap(), item_id: k1drive_tree::CloudItemId::new("T") };
        drives.open(&folder.drive_id, Some(DriveKind::SharePoint));
        CloudFileSystem { id: CloudFileSystemId::new(id), folder, shown_at: LocalItemId::new(shown_at), drive_kind: Some(DriveKind::SharePoint), library_rule: None, is_drive_root, inside: None }
    };
    let shared = [shared(2, "b!whole", 20, true), shared(3, "b!part", 30, false)];
    assert_eq!(refusal(&drives, &shared, root, 1), None, "the account's own is a person's OneDrive");
    assert_eq!(refusal(&drives, &shared, 20, 1), Some(Reason::NameReserved));
    assert_eq!((refusal(&drives, &shared, 21, 2), refusal(&drives, &shared, 30, 1)), (None, None));
}
