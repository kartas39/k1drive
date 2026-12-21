//! The items the rows say the cloud has under one name of a directory.
//!
//! Under the same name, byte for byte, OneDrive has one item: two rows that say otherwise
//! are rows of a listing that is being written, page by page — the page that moves the
//! first away is still to come — or rows a full listing mends. Google Drive holds any
//! number of items under one name (`NameRule::NotUnique`): the listing that ends gives
//! every one but the first a duplicate number (`item_store`'s `duplicate_numbers`), and
//! until it ended the second waits for it.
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

use k1drive_cloud::NameRule;

use super::item_decision::{ItemAnswers, ItemCase, ItemDecision, Overruling};
use super::plan_items::PlanItems;
use super::sync_step::{FolderStep, SyncStep};
use super::{PlanFault, WaitReason};
use crate::model::{ItemPlace, LocalItemId};
use crate::FoldedName;

/// What stands against an item coming to the place the cloud has it at, among the other
/// items the cloud is said to have there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EarlierNameHolder {
    /// No row with a lower id has a name that folds to the item's.
    None,
    /// One has the very name.
    OfSameName,
    /// One has another name that folds to the item's.
    OfNameFoldedToOne,
}

/// What becomes of an item that comes to the cloud's place here, when another row says
/// the cloud has an item under that name; `None` when it comes.
///
/// - While a listing is under way it waits for the listing, whichever way the names are
///   one.
/// - With none under way, the very name on two rows is, under a rule of one item per name,
///   what the cloud cannot have: a full listing mends the rows. Under
///   `NameRule::NotUnique` it is two items, and the second waits for the next listing's
///   end, which gives it its number: one a step of this folder confirmed since the last.
///   Two names that fold to one are two items.
pub(crate) fn decide_second_holder(item: LocalItemId, earlier: EarlierNameHolder, is_listing_under_way: bool, rule: NameRule) -> Option<ItemDecision> {
    match (earlier, is_listing_under_way, rule) {
        (EarlierNameHolder::None, ..) => None,
        (EarlierNameHolder::OfSameName | EarlierNameHolder::OfNameFoldedToOne, true, _) => Some(ItemDecision::Wait(WaitReason::Listing)),
        (EarlierNameHolder::OfSameName, false, NameRule::Unique(_)) => Some(ItemDecision::Fault(PlanFault::FullListingNeeded(item))),
        (EarlierNameHolder::OfSameName, false, NameRule::NotUnique) => Some(ItemDecision::Wait(WaitReason::Listing)),
        (EarlierNameHolder::OfNameFoldedToOne, false, _) => None,
    }
}

/// Of the items the cloud is said to have under one name of a directory, the one with the
/// lowest id is shown or moved here to that place by this plan; what becomes of every other
/// one is [`decide_second_holder`].
pub(crate) fn bring_one_holder_of_each_name_here(cases: &[ItemCase<'_>], items: &PlanItems<'_>, answers: &ItemAnswers) -> Vec<Overruling> {
    let mut overrulings = Vec::new();
    for case in cases {
        let id = case.item.local_item_id;
        let comes_to_clouds_place = matches!(answers.find(id), Some(ItemDecision::Step(SyncStep::Folder(FolderStep::ShowItem { .. } | FolderStep::MoveItem { .. } | FolderStep::TakeMoveBack { .. }))));
        let Some(place) = case.item.cloud.as_ref().and_then(|cloud| cloud.place.as_ref()).filter(|_| comes_to_clouds_place) else { continue };
        let earlier: Vec<LocalItemId> = items.list_in_cloud_with_name(place.parent_local_item_id, &items.fold(&place.name)).into_iter().filter(|holder| *holder < id).collect();
        let has_same_name = |holder: &LocalItemId| items.find(*holder).and_then(|row| row.cloud.as_ref()).and_then(|cloud| cloud.place.as_ref()).is_some_and(|held| held.name == place.name);
        let earlier = match (earlier.is_empty(), earlier.iter().any(has_same_name)) {
            (true, _) => EarlierNameHolder::None,
            (false, true) => EarlierNameHolder::OfSameName,
            (false, false) => EarlierNameHolder::OfNameFoldedToOne,
        };
        overrulings.extend(decide_second_holder(id, earlier, case.is_listing_under_way, items.name_rule()).map(|decision| Overruling::of(id, decision)));
    }
    overrulings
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
