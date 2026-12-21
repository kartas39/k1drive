//! The items the rows say the cloud has under one name of a directory.
//!
//! OneDrive has one item under each own name, the name it has the item under itself
//! (`Item::cloud_own_name`): two rows of the very own name are rows of a listing that is being
//! written, page by page — the page that moves the first away is still to come — or rows a full
//! listing mends. Two items of two own names, also of two that fold to one (as two shown names
//! below), can be shown under one name, two long names shortened to one: the end of a listing
//! gives the second a duplicate number (`item_store`'s `duplicate_numbers`), which a number
//! written between two listings would not do safely (it would read as a rename in the cloud, and
//! undo one made here and not sent), so until then the second waits for it, also after a move and
//! after the update of the store.
//! Google Drive holds any number of items under one name (`NameRule::NotUnique`): the listing
//! that ends numbers every one but the first, and until it ended the second waits for it.
//!
//! Under two names the plan's own rule folds to one (`FoldedName`), the cloud is the
//! judge: once no listing is under way it has listed both, so they are two items, and each
//! is shown under its own name. While a listing is being written the second waits for it,
//! as the first may only have been renamed.
//!
//! An item that comes back from under its temporary name is shown here at another place
//! than the cloud's (`ShowItemAtLocalPlace`), and no row need say the cloud has anything
//! there. So the items that steps of one plan bring here to one name are settled apart,
//! by the places the steps bring them to (`wait_for_items_brought_to_the_same_name`).

use std::collections::BTreeMap;
use std::ffi::OsStr;

use k1drive_cloud::NameRule;

use super::item_decision::{ItemAnswers, ItemCase, ItemDecision, Overruling};
use super::plan_items::PlanItems;
use super::sync_step::{FolderStep, SyncStep};
use super::{PlanFault, WaitReason};
use crate::model::{Item, ItemPlace, LocalItemId};
use crate::FoldedName;

/// What stands against an item coming to the place the cloud has it at, among the other
/// items the cloud is said to have there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EarlierNameHolder {
    /// No row with a lower id has a name that folds to the item's.
    None,
    /// One is shown under the very name, and has the very own name of the item.
    OfSameName,
    /// One is shown under the very name, and has another own name, also one that folds to
    /// the item's: the end of a listing numbers one of the two.
    OfSameShownName,
    /// One is shown under another name that folds to the item's.
    OfNameFoldedToOne,
}

/// What becomes of an item that comes to the cloud's place here, when another row says
/// the cloud has an item under that name; `None` when it comes.
///
/// - While a listing is under way it waits for the listing, whichever way the names are
///   one.
/// - One shown name of two own names is two items under either rule, and the second waits
///   for the next listing's end, which gives it its number.
/// - With none under way, the very own name on two rows is, under a rule of one item per
///   name, what the cloud cannot have: a full listing mends the rows. Under
///   `NameRule::NotUnique` it is two items, and the second waits for the next listing's
///   end, which gives it its number: one a step of this folder confirmed since the last.
///   Two names that fold to one are two items.
pub(crate) fn decide_second_holder(item: LocalItemId, earlier: EarlierNameHolder, is_listing_under_way: bool, rule: NameRule) -> Option<ItemDecision> {
    match (earlier, is_listing_under_way, rule) {
        (EarlierNameHolder::None, ..) => None,
        (EarlierNameHolder::OfSameShownName, ..) => Some(ItemDecision::Wait(WaitReason::Listing)),
        (EarlierNameHolder::OfSameName | EarlierNameHolder::OfNameFoldedToOne, true, _) => Some(ItemDecision::Wait(WaitReason::Listing)),
        (EarlierNameHolder::OfSameName, false, NameRule::Unique(_)) => Some(ItemDecision::Fault(PlanFault::FullListingNeeded(item))),
        (EarlierNameHolder::OfSameName, false, NameRule::NotUnique) => Some(ItemDecision::Wait(WaitReason::Listing)),
        (EarlierNameHolder::OfNameFoldedToOne, false, _) => None,
    }
}

/// Of the items the cloud is said to have under one name of a directory, the one with the
/// lowest id is shown or moved here to that place by this plan; what becomes of every other
/// one is [`decide_second_holder`]. So also of an item that waits for another one which the
/// folder shows at that place and the cloud has there as well: that one holds the name
/// whatever its id, and has nothing to do that would free it.
pub(crate) fn bring_one_holder_of_each_name_here(cases: &[ItemCase<'_>], items: &PlanItems<'_>, answers: &ItemAnswers) -> Vec<Overruling> {
    let mut overrulings = Vec::new();
    for case in cases {
        let id = case.item.local_item_id;
        let Some(place) = find_cloud_place(case.item) else { continue };
        let earlier: Vec<LocalItemId> = match answers.find(id) {
            Some(ItemDecision::Step(SyncStep::Folder(FolderStep::ShowItem { .. } | FolderStep::MoveItem { .. } | FolderStep::TakeMoveBack { .. }))) => {
                items.list_in_cloud_with_name(place.parent_local_item_id, &items.fold(&place.name)).into_iter().filter(|holder| *holder < id).collect()
            }
            Some(ItemDecision::Wait(WaitReason::AnotherItem(shown))) if is_shown_and_held_at(items, *shown, place) => vec![*shown],
            _ => continue,
        };
        let earlier = decide_earlier_holder(items, case.item, place, &earlier);
        overrulings.extend(decide_second_holder(id, earlier, case.is_listing_under_way, items.name_rule()).map(|decision| Overruling::of(id, decision)));
    }
    overrulings
}

fn find_cloud_place(row: &Item) -> Option<&ItemPlace> {
    row.cloud.as_ref().and_then(|cloud| cloud.place.as_ref())
}

/// Whether the folder shows `shown` at `place`, and the cloud has it under a name there that
/// folds to that one's.
fn is_shown_and_held_at(items: &PlanItems<'_>, shown: LocalItemId, place: &ItemPlace) -> bool {
    let Some(row) = items.find(shown) else { return false };
    let is_shown_there = row.local.as_ref().and_then(|local| local.place.as_ref()) == Some(place);
    is_shown_there && find_cloud_place(row).is_some_and(|held| held.parent_local_item_id == place.parent_local_item_id && items.fold(&held.name) == items.fold(&place.name))
}

/// What the `earlier` holders of the name `place`, at which the cloud has `item`, are to it:
/// one of the same own name counts first, as the numbers leave such two alone, then one of
/// the same shown name. Own names are told apart by their bytes, as the numbers tell them: two
/// that fold to one are two items the cloud listed, as two such shown names are. Under a rule of
/// one item per name a holder of another own name that was moved here, its move not sent, is
/// none: it leaves the name once the move is sent, and the numbers leave it out until then, so
/// that no listing would end a wait for it.
fn decide_earlier_holder(items: &PlanItems<'_>, item: &Item, place: &ItemPlace, earlier: &[LocalItemId]) -> EarlierNameHolder {
    // A row the cloud has a place for has an own name; the shown one stands in where it has none.
    let own_name = |row: &Item, place: &ItemPlace| row.cloud_own_name.as_deref().map_or(place.name.as_os_str(), OsStr::new).to_owned();
    let item_own_name = own_name(item, place);
    let is_moved_here_unsent = |row: &Item| row.local.as_ref().and_then(|local| local.place.as_ref()).is_some_and(|local| row.synced_place.as_ref() != Some(local));
    let is_left_out = |row: &Item| matches!(items.name_rule(), NameRule::Unique(_)) && is_moved_here_unsent(row);
    let kinds: Vec<EarlierNameHolder> = earlier
        .iter()
        .filter_map(|holder| items.find(*holder))
        .filter_map(|row| find_cloud_place(row).map(|held| (row, held)))
        .filter_map(|(row, held)| match (held.name == place.name, own_name(row, held) == item_own_name) {
            (true, true) => Some(EarlierNameHolder::OfSameName),
            (true, false) if is_left_out(row) => None,
            (true, false) => Some(EarlierNameHolder::OfSameShownName),
            (false, _) => Some(EarlierNameHolder::OfNameFoldedToOne),
        })
        .collect();
    [EarlierNameHolder::OfSameName, EarlierNameHolder::OfSameShownName, EarlierNameHolder::OfNameFoldedToOne].into_iter().find(|kind| kinds.contains(kind)).unwrap_or(EarlierNameHolder::None)
}

/// An item that comes back from under its temporary name (`ShowItemAtLocalPlace`) waits for
/// another item that a step of this plan brings here to the same name, as the cloud
/// compares names: `ShowItem`, `MoveItem` and `TakeMoveBack` to the cloud's place,
/// `RenameToConflictCopy` to its copy's name, or another `ShowItemAtLocalPlace`, of which the
/// one with the lower id goes first.
///
/// All steps of one plan may run in any order, so no two of them may bring an item to one
/// name. The item the cloud has under the name a file was on its way to may come there in the
/// same plan as the file: both files of an exchange were changed elsewhere, or another
/// device took the name. Only the answers tell whether that item comes here or is being
/// removed, so they are read and not the rows. The next plan sees the other item shown, and
/// shows this one under a conflict copy's name at once: the user never sees it renamed. An
/// item that itself waits, for a listing say, is not waited for: the item then comes back
/// at its name, and steps aside later, by the rules of the names here.
pub(crate) fn wait_for_items_brought_to_the_same_name(cases: &[ItemCase<'_>], items: &PlanItems<'_>, answers: &ItemAnswers) -> Vec<Overruling> {
    // For each directory and folded name, the items brought there, each with whether it comes back from under its temporary name.
    let mut brought: BTreeMap<(LocalItemId, FoldedName), Vec<(bool, LocalItemId)>> = BTreeMap::new();
    for case in cases {
        let Some(ItemDecision::Step(SyncStep::Folder(step))) = answers.find(case.item.local_item_id) else { continue };
        let place_in_cloud = || case.item.cloud.as_ref().and_then(|cloud| cloud.place.clone());
        let (place, comes_back) = match step {
            FolderStep::ShowItemAtLocalPlace { place, .. } => (Some(place.clone()), true),
            FolderStep::ShowItem { .. } | FolderStep::MoveItem { .. } | FolderStep::TakeMoveBack { .. } => (place_in_cloud(), false),
            FolderStep::RenameToConflictCopy { name, .. } => {
                let directory = case.item.local.as_ref().and_then(|local| local.place.as_ref()).map(|place| place.parent_local_item_id);
                (directory.map(|directory| ItemPlace { parent_local_item_id: directory, name: name.clone() }), false)
            }
            FolderStep::MoveToTemporaryName { .. } | FolderStep::RemoveItem { .. } | FolderStep::TakeCloudContent { .. } | FolderStep::DownloadContent { .. } => (None, false),
        };
        if let Some(place) = place {
            brought.entry((place.parent_local_item_id, items.fold(&place.name))).or_default().push((comes_back, case.item.local_item_id));
        }
    }
    let mut overrulings = Vec::new();
    for mut comers in brought.into_values() {
        // One that does not come back from under its temporary name first, then by id.
        comers.sort();
        let first = comers[0].1;
        let waiting = comers.iter().skip(1).filter(|(comes_back, _)| *comes_back);
        overrulings.extend(waiting.map(|(_, item)| Overruling::of(*item, ItemDecision::Wait(WaitReason::AnotherItem(first)))));
    }
    overrulings
}
