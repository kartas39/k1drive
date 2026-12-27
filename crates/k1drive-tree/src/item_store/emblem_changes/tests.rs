use std::ffi::OsStr;
use std::sync::{Arc, Mutex};

use k1drive_reason::Reason;

use super::*;
use crate::item_store::tests::listed_drive::{listed_directory, listed_file, reference, store_with_listed_root, write_listing_of_changes};
use crate::item_store::tests::shown_items::{bound, row, show_listed_directory, show_listed_file};
use crate::item_store::tests::{make_directory, make_file, place};
use crate::model::{ContentPresence, ContentVersion, LocalVersionChange};
use crate::sync_plan::ItemVersions;
use crate::{ConfirmedItem, FactStanding, Refusal, RefusedVersion, SpaceRefusal, StepCommitOutcome, Store};

const ROOT: LocalItemId = LocalItemId::ROOT;

/// A store whose emblem changes are watched, with what was told since it was last looked at.
struct WatchedStore {
    store: Store,
    told: Arc<Mutex<Vec<EmblemChanges>>>,
}

impl WatchedStore {
    fn new(tree: TreeStore) -> Self {
        let (store, told) = (Store::new(tree), Arc::<Mutex<Vec<EmblemChanges>>>::default());
        let watcher_told = Arc::clone(&told);
        store.call_blocking(move |tree| tree.watch_emblem_changes(Box::new(move |changes| watcher_told.lock().unwrap().push(changes)))).unwrap();
        Self { store, told }
    }

    /// What one job that does `write` tells: the report comes before the job's answer.
    fn told_after<T: Send + 'static>(&self, write: impl FnOnce(&mut TreeStore) -> T + Send + 'static) -> (T, Vec<EmblemChanges>) {
        let done = self.store.call_blocking(move |tree| Ok(write(tree))).unwrap();
        (done, std::mem::take(&mut *self.told.lock().unwrap()))
    }

    fn told<T: Send + 'static>(&self, write: impl FnOnce(&mut TreeStore) -> T + Send + 'static) -> Vec<EmblemChanges> {
        self.told_after(write).1
    }
}

fn items<const N: usize>(items: [LocalItemId; N]) -> Vec<EmblemChanges> {
    vec![EmblemChanges::Items(items.to_vec())]
}

fn save(tree: &mut TreeStore, item: LocalItemId, size: u64) {
    tree.item_store().apply(&LocalVersionChange::ClosedChanged { item, size, mtime: 7, mtime_nsec: 0 }).unwrap();
}

#[test]
fn an_item_is_told_when_it_turns_unsent_or_agreed_and_not_when_it_is_written_the_same() {
    let mut tree = store_with_listed_root();
    let file = show_listed_file(&mut tree, "F", "R", "f", "h1");
    let watched = WatchedStore::new(tree);

    let (made, told) = watched.told_after(|tree| make_file(tree, ROOT, "new"));
    assert_eq!(told, items([made]), "made here: unsent");
    assert_eq!(watched.told(move |tree| tree.item_store().set_content_presence(file, ContentPresence::OnDisk).unwrap()), [], "the root's counts have no emblem");
    assert_eq!(watched.told(move |tree| save(tree, file, 9)), items([file]), "saved: unsent, at the top of the folder");
    assert_eq!(watched.told(move |tree| save(tree, file, 10)), [], "saved again: unsent still");

    // The cloud has the very content the file has now: the plan only agrees the two sides.
    let hashed = watched.told(move |tree| {
        let versions = ItemVersions::of(&row(tree, file));
        assert_eq!(tree.item_store().commit_hash_local_content(&versions, &"h2".to_owned().into()).unwrap(), StepCommitOutcome::Written);
        write_listing_of_changes(tree, &[listed_file("F", "R", "f", (10, "h2"), "e2")]);
    });
    assert_eq!(hashed, [], "its hash and the cloud's content change no emblem");
    let agreed = watched.told(move |tree| {
        let versions = ItemVersions::of(&row(tree, file));
        assert_eq!(tree.item_store().commit_agree_on_content(&versions).unwrap(), StepCommitOutcome::Written);
    });
    assert_eq!(agreed, items([file]), "agreed on with no step towards the cloud");

    // Moved, and moved back by the cloud's own move: the place is agreed on.
    assert_eq!(watched.told(move |tree| tree.item_store().apply(&LocalVersionChange::Moved { item: file, place: place(ROOT, "g"), is_name_ignored: false }).unwrap()), items([file]));
    let agreed = watched.told(move |tree| {
        write_listing_of_changes(tree, &[listed_file("F", "R", "g", (10, "h2"), "e3")]);
        let versions = ItemVersions::of(&row(tree, file));
        assert_eq!(tree.item_store().commit_agree_on_place(&versions).unwrap(), StepCommitOutcome::Written);
    });
    assert_eq!(agreed, items([file]));
}

#[test]
fn a_change_of_the_ignored_names_tells_the_items_it_turned() {
    let mut tree = store_with_listed_root();
    let waiting = make_file(&mut tree, ROOT, "big.iso");
    make_file(&mut tree, ROOT, "other.txt");
    let watched = WatchedStore::new(tree);
    let ignores_iso = |name: &OsStr| name.to_string_lossy().ends_with(".iso");
    assert_eq!(watched.told(move |tree| tree.item_store().rewrite_ignored_names(&ignores_iso).unwrap()), items([waiting]));
    assert_eq!(watched.told(move |tree| tree.item_store().rewrite_ignored_names(&ignores_iso).unwrap()), [], "the same list");
    assert_eq!(watched.told(move |tree| tree.item_store().rewrite_ignored_names(&|_| false).unwrap()), items([waiting]), "taken off the list: it waits again");
}

#[test]
fn a_refusal_that_comes_is_replaced_or_forgotten_is_told() {
    let mut tree = store_with_listed_root();
    let file = make_file(&mut tree, ROOT, "refused");
    let watched = WatchedStore::new(tree);
    let refuse = move |tree: &mut TreeStore| {
        let item = row(tree, file);
        let refusal = Refusal { reason: Reason::Forbidden, version: RefusedVersion::Shown(item.local.clone().unwrap()) };
        assert_eq!(tree.step_memory().remember_refusal(file, item.unsent_since, &refusal).unwrap(), FactStanding::StillSaid);
    };
    assert_eq!(watched.told(refuse), items([file]));
    assert_eq!(watched.told(refuse), [], "refused again");
    let refuse_for_space = move |tree: &mut TreeStore| {
        let item = row(tree, file);
        let content: ContentVersion = item.local.clone().unwrap().content.unwrap();
        assert_eq!(tree.step_memory().remember_space_refusal(file, item.unsent_since, &SpaceRefusal { content, free_space: 1 }).unwrap(), FactStanding::StillSaid);
    };
    assert_eq!(watched.told(refuse_for_space), [], "another fact kept beside it");
    assert_eq!(watched.told(|tree| assert_eq!(tree.step_memory().forget_refusals_for(&Reason::Forbidden).unwrap(), 1)), items([file]), "forgotten, with another fact left in the row");
    assert_eq!(watched.told(refuse), items([file]));
    assert_eq!(watched.told(move |tree| tree.bench_sql(&format!("DELETE FROM step_memory WHERE local_item_id = {file}")).unwrap()), items([file]), "forgotten whole");
}

/// The refusal is of the version it was given for: what is written since ends it, with no write
/// of the memory.
#[test]
fn a_refused_item_that_is_written_is_told() {
    let mut tree = store_with_listed_root();
    let [refused, other] = ["refused", "other"].map(|name| make_file(&mut tree, ROOT, name));
    let item = row(&mut tree, refused);
    let refusal = Refusal { reason: Reason::Forbidden, version: RefusedVersion::Shown(item.local.clone().unwrap()) };
    assert_eq!(tree.step_memory().remember_refusal(refused, item.unsent_since, &refusal).unwrap(), FactStanding::StillSaid);
    let watched = WatchedStore::new(tree);
    assert_eq!(watched.told(move |tree| save(tree, refused, 9)), items([refused]), "unsent before and after");
    assert_eq!(watched.told(move |tree| save(tree, other, 9)), [], "never refused");
    let rename = move |tree: &mut TreeStore| {
        tree.item_store().apply(&LocalVersionChange::Moved { item: refused, place: place(ROOT, "renamed"), is_name_ignored: false }).unwrap();
    };
    assert_eq!(watched.told(rename), items([refused]));
}

#[test]
fn a_merge_and_a_commit_towards_the_cloud_tell_the_item_that_is_agreed_and_a_pin_handed_over_the_whole_folder() {
    let mut tree = store_with_listed_root();
    let mut make_pair = |item_id: &str, name: &str| {
        let made = make_directory(&mut tree, ROOT, name);
        write_listing_of_changes(&mut tree, &[listed_directory(item_id, "R", name, "e")]);
        (made, bound(&mut tree, item_id).local_item_id)
    };
    let ((made, listed), (made_too, pinned)) = (make_pair("D", "d"), make_pair("P", "p"));
    let sent = show_listed_file(&mut tree, "F", "R", "f", "h1");
    tree.item_store().set_item_pin(pinned, true).unwrap();
    save(&mut tree, sent, 9);
    let watched = WatchedStore::new(tree);
    let merge = |local: LocalItemId, cloud: LocalItemId| {
        move |tree: &mut TreeStore| {
            let versions = [local, cloud].map(|item| ItemVersions::of(&row(tree, item)));
            assert_eq!(tree.item_store().commit_merge_items(&versions[0], &versions[1]).unwrap(), StepCommitOutcome::Written);
        }
    };
    assert_eq!(watched.told(merge(made, listed)), items([made]));
    assert_eq!(watched.told(merge(made_too, pinned)), [EmblemChanges::WholeFolder], "the pin goes over with the binding");
    let told = watched.told(move |tree| {
        let versions = ItemVersions::of(&row(tree, sent));
        let content = ContentVersion::Hashed { size: 9, mtime: 1000, mtime_nsec: 0, hash: Some("h9".into()), content_tag: None };
        let confirmed = ConfirmedItem { web_link_extension: None, rewritten_from: None, item: reference("F"), parent: reference("R"), name: "f".into(), content: Some(content), item_tag: "e2".into() };
        assert_eq!(tree.item_store().commit_send_content(&versions, &confirmed, None).unwrap(), StepCommitOutcome::Written);
    });
    assert_eq!(told, items([sent]));
}

#[test]
fn a_mark_of_a_pin_set_or_gone_tells_the_whole_folder_once() {
    let mut tree = store_with_listed_root();
    let directory = show_listed_directory(&mut tree, "D", "R", "d");
    let files: Vec<LocalItemId> = (0..3).map(|n| show_listed_file(&mut tree, &format!("F{n}"), "D", &format!("f{n}"), &format!("h{n}"))).collect();
    let watched = WatchedStore::new(tree);
    let whole_folder = [EmblemChanges::WholeFolder];
    let together = files.clone();
    assert_eq!(watched.told(move |tree| tree.item_store().set_item_pins(&together, true).unwrap()), whole_folder, "a selection, told once");
    assert_eq!(watched.told(move |tree| tree.item_store().set_item_pins(&files, true).unwrap()), [], "pinned already");
    assert_eq!(watched.told(move |tree| tree.item_store().set_item_pins(&[directory], true).unwrap()), whole_folder);
    assert_eq!(watched.told(move |tree| tree.item_store().set_item_pins(&[ROOT], false).unwrap()), whole_folder, "Unpin All");
}

#[test]
fn a_pin_that_goes_over_to_another_item_with_its_binding_tells_the_whole_folder() {
    let mut tree = store_with_listed_root();
    let [pinned, other] = ["F", "G"].map(|item| show_listed_file(&mut tree, item, "R", item, &format!("h-{item}")));
    tree.item_store().set_item_pin(pinned, true).unwrap();
    let watched = WatchedStore::new(tree);
    let save_over = |replaced: LocalItemId| {
        move |tree: &mut TreeStore| {
            let replacing = make_file(tree, ROOT, "f.tmp");
            tree.item_store().apply(&LocalVersionChange::SavedOver { replacing, replaced }).unwrap();
        }
    };
    assert_eq!(watched.told(save_over(pinned)), [EmblemChanges::WholeFolder]);
    assert!(!watched.told(save_over(other)).contains(&EmblemChanges::WholeFolder), "a binding with no mark");
}

#[test]
fn an_exception_that_moves_tells_the_whole_folder_and_a_directory_with_none_below_does_not() {
    let mut tree = store_with_listed_root();
    let kept = show_listed_directory(&mut tree, "K", "R", "kept");
    let inner = show_listed_directory(&mut tree, "I", "K", "inner");
    let plain = show_listed_directory(&mut tree, "P", "K", "plain");
    let excepted = show_listed_file(&mut tree, "F", "I", "f", "h1");
    tree.item_store().set_item_pin(kept, true).unwrap();
    tree.item_store().set_item_pin(excepted, false).unwrap();
    let watched = WatchedStore::new(tree);
    let move_to = |item: LocalItemId, directory: LocalItemId, name: &'static str| move |tree: &mut TreeStore| tree.item_store().apply(&LocalVersionChange::Moved { item, place: place(directory, name), is_name_ignored: false }).unwrap();

    assert_eq!(watched.told(move_to(inner, ROOT, "inner")), [EmblemChanges::WholeFolder], "with the exception below it: the pinned directory is whole again");
    assert_eq!(watched.told(move_to(excepted, kept, "f")), [EmblemChanges::WholeFolder], "by itself");
    assert_eq!(watched.told(move_to(excepted, kept, "g")), [], "a new name in the same directory, unsent before");
    assert!(!watched.told(move_to(plain, ROOT, "plain")).contains(&EmblemChanges::WholeFolder), "nothing excepted below it");
    assert!(!watched.told(move |tree| tree.item_store().apply(&LocalVersionChange::Removed { item: plain }).unwrap()).contains(&EmblemChanges::WholeFolder), "removed, while an exception stands elsewhere");
    let shown = watched.told(|tree| show_listed_directory(tree, "N", "K", "new"));
    assert!(!shown.contains(&EmblemChanges::WholeFolder), "shown, while an exception stands elsewhere");
}

#[test]
fn more_items_of_one_directory_than_are_told_one_by_one_are_told_as_the_directory() {
    let [a, b] = [2, 3].map(LocalItemId::new);
    let many = |directory: Option<LocalItemId>, first: i64, count: usize| -> Vec<(LocalItemId, Option<LocalItemId>)> { (first..).take(count).map(|id| (LocalItemId::new(id), directory)).collect() };
    let ids = |first: i64, count: usize| -> Vec<LocalItemId> { (first..).take(count).map(LocalItemId::new).collect() };
    assert_eq!(decide_items_to_tell(&many(Some(a), 100, TOLD_ONE_BY_ONE)), EmblemChanges::Items(ids(100, TOLD_ONE_BY_ONE)));
    let noted = [many(Some(a), 100, TOLD_ONE_BY_ONE + 1), many(Some(b), 200, 1), vec![(a, Some(ROOT))]].concat();
    assert_eq!(decide_items_to_tell(&noted), EmblemChanges::Items(vec![a, LocalItemId::new(200)]), "the directory once, though it is noted itself");
    assert_eq!(decide_items_to_tell(&many(Some(ROOT), 100, TOLD_ONE_BY_ONE + 1)), EmblemChanges::WholeFolder, "at the top of the folder");
    assert_eq!(decide_items_to_tell(&many(None, 100, TOLD_ONE_BY_ONE + 1)), EmblemChanges::Items(Vec::new()), "what the folder does not show");
    assert_eq!(decide_items_to_tell(&[(b, Some(ROOT)), (ROOT, None)]), EmblemChanges::WholeFolder);
}

#[test]
fn a_job_taken_back_tells_nothing() {
    let mut tree = store_with_listed_root();
    let directory = show_listed_directory(&mut tree, "D", "R", "d");
    let file = show_listed_file(&mut tree, "F", "D", "f", "h1");
    let watched = WatchedStore::new(tree);
    let (refused, told) = watched.told_after(move |tree| tree.item_store().apply(&LocalVersionChange::Removed { item: directory }).is_err());
    assert_eq!((refused, told), (true, vec![]), "refused: the directory is not empty");
    let taken_back = move |tree: &mut TreeStore| {
        let transaction = tree.conn.transaction().unwrap();
        assert_eq!(transaction.execute("UPDATE items SET unsent_since = 5 WHERE local_item_id = ?1", [file.as_i64()]).unwrap(), 1);
        transaction.rollback().unwrap();
    };
    assert_eq!(watched.told(taken_back), []);
}

#[test]
fn the_directories_whose_count_turned_to_or_from_0_are_told_after_the_job() {
    let mut tree = store_with_listed_root();
    let a = show_listed_directory(&mut tree, "A", "R", "a");
    let b = show_listed_directory(&mut tree, "B", "A", "b");
    show_listed_file(&mut tree, "F", "B", "f", "h1");
    let file = bound(&mut tree, "F").local_item_id;
    let watched = WatchedStore::new(tree);
    let (one, told) = watched.told_after(move |tree| make_file(tree, b, "one"));
    assert_eq!(told, items([a, b, one]), "nothing was unsent below either; the root has no emblem");
    let (two, told) = watched.told_after(move |tree| make_file(tree, b, "two"));
    assert_eq!(told, items([two]), "a count that does not turn to or from 0");
    assert_eq!(watched.told(move |tree| tree.item_store().set_content_presence(file, ContentPresence::OnDisk).unwrap()), items([a, b]), "the last online-only file below them is downloaded");
}
