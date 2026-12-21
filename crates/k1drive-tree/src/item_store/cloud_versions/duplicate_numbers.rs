//! The duplicate numbers a listing that ends gives, where the folder would show two items of the
//! cloud under one name of a directory: every holder of the shown name but one is shown under a
//! number from then on, the first from 2 whose name is free in the directory
//! ([`crate::duplicate_number`]), put into its own name ([`make_shown_name`](crate::make_shown_name)).
//!
//! **When.** At the end of a listing, in its last page's transaction, to the items of its file
//! system alone, and never while one of it is under way: a swap of two names split over two pages
//! reads as two holders of one name for a moment, and a number given then would stay. A number is
//! written as the cloud's place: given between two listings it would read as a rename made in the
//! cloud, and could undo a rename made here that is not sent yet.
//!
//! **Which** (`decide_numbered`). Google Drive holds any number of items under one name
//! (`NameRule::NotUnique`): of the holders, the item the folder shows under it keeps it, else the
//! one the two sides agree is there, else the one of the lowest id. An item shown here keeps its
//! path when another of its name comes, made in Drive or by a request of this folder a moment
//! before a listing brought the other.
//!
//! **Under a rule of one item per name** (OneDrive's) the cloud has one item under each own name,
//! and still two can be shown under one name: a web link is shown with its extension, under a name
//! the cloud gives no item, and two names longer than Linux takes are shortened to one where they
//! differ in their middle alone ([`crate::shown_name`]). So where every holder has an own name of
//! its own, all but the first are numbered: first the one shown under its very own name, which the
//! cloud gives it, then one shown without a number, then a numbered one; of these the one the
//! folder shows there, then the one agreed on there, then the lowest id. An own name of its own
//! folds to none of the others', or differs in its bytes from one that folds to it and is
//! shortened to the same shown name: the plan tells own names apart by their bytes
//! (`cloud_name_holders`), and a full listing would list the two again. Two of the very own name
//! are rows that are not what the cloud has, which a full listing mends, and two of own names
//! that fold to one, shown under two names, are each shown under its own: none is numbered. Nor
//! is an item moved or renamed here, and not in the cloud, whose move is not sent yet: where both
//! sides moved an item the cloud's place wins, and the number would undo what the person did; the
//! item leaves the name once its move is sent. One the cloud moved as well goes to the cloud's
//! place whatever is done here, and is numbered as any other.
//!
//! **Which rows.** A second holder can only have come where what the cloud has is not what the
//! two sides agree on: the names of the rows `items_changed_in_cloud` holds are the ones
//! asked. A name an item shows here is free for that item: one shown under the number it is
//! given is agreed on at once, as after a store is rebuilt over a folder that showed it so.
//!
//! **Tested** in the listing's tests (`cloud_versions/tests`):
// test: a_second_item_of_one_name_is_shown_under_a_number_once_the_listing_ends
// test: the_end_of_another_file_systems_listing_gives_no_number
// test: the_item_the_folder_shows_keeps_its_name_and_the_one_that_comes_is_numbered
// test: a_number_stays_when_the_other_item_goes_and_goes_when_the_name_changes
// test: under_onedrives_rule_no_number_is_given
// test: under_onedrives_rule_a_web_link_is_numbered_and_the_file_of_its_name_keeps_it
// test: under_onedrives_rule_a_numbered_web_link_gives_its_name_up_to_an_item_whose_own_it_is
// test: an_item_shown_here_under_a_number_is_given_that_number
// test: two_long_names_shortened_to_one_are_told_apart_by_a_number
// test: under_onedrives_rule_the_item_shown_under_its_own_name_keeps_it_from_a_shortened_one
// test: under_onedrives_rule_the_item_shown_keeps_a_shortened_name_from_one_that_comes
// test: under_onedrives_rule_an_item_renamed_here_and_not_sent_is_not_numbered
// test: under_onedrives_rule_an_item_renamed_on_both_sides_is_numbered
// test: a_name_that_ends_as_a_number_does_is_shown_as_it_is
// test: with_every_number_taken_an_item_is_left_as_it_was

use std::collections::BTreeSet;
use std::ffi::OsString;

use k1drive_cloud::NameRule;
use rusqlite::Transaction;

use crate::cloud_file_system::CloudFileSystemId;
use crate::duplicate_number::find_free_number;
use crate::item_store::item_row::{find_item_at, list_changed_in_cloud, list_children_in_cloud_with_folded_name, write_item};
use crate::model::{Item, ItemPlace, LocalItemId};
use crate::shown_name::make_shown_name;
use crate::{meta, FoldedName, TreeError};

/// How many rows of what changed in the cloud are read at once.
const ROWS_READ_AT_ONCE: usize = 1000;

fn cloud_place(item: &Item) -> Option<&ItemPlace> {
    item.cloud.as_ref().and_then(|cloud| cloud.place.as_ref())
}

/// Gives the numbers ([`self`]) of `file_system`, whose listing ends, in the store behind `tx`.
pub(super) fn give_duplicate_numbers(tx: &Transaction<'_>, file_system: CloudFileSystemId) -> Result<(), TreeError> {
    let rule = meta::name_rule(tx)?;
    let mut asked: BTreeSet<(LocalItemId, OsString)> = BTreeSet::new();
    let mut after = None;
    loop {
        let changed = list_changed_in_cloud(tx, after, ROWS_READ_AT_ONCE)?;
        let Some(last) = changed.last() else { return Ok(()) };
        after = Some(last.local_item_id);
        for place in changed.iter().filter(|item| item.cloud_file_system == file_system).filter_map(cloud_place) {
            if asked.insert((place.parent_local_item_id, place.name.clone())) {
                number_second_holders(tx, place, rule)?;
            }
        }
    }
}

/// Every holder of the shown name `place` that does not keep it, under the drive's `rule`
/// ([`decide_numbered`]), is shown under a number, put into its own name.
fn number_second_holders(tx: &Transaction<'_>, place: &ItemPlace, rule: NameRule) -> Result<(), TreeError> {
    let directory = place.parent_local_item_id;
    let holders = list_children_in_cloud_with_folded_name(tx, directory, &FoldedName::of(&place.name, rule))?;
    let numbered = decide_numbered(&holders, place, rule);
    for holder in holders.into_iter().enumerate().filter(|(at, _)| numbered.contains(at)).map(|(_, holder)| holder) {
        let id = holder.local_item_id;
        let Some(own_name) = holder.cloud_own_name.clone() else { continue };
        let extension = holder.cloud_web_link_extension.clone();
        let is_taken = |candidate: &std::ffi::OsStr| -> bool {
            let is_shown = find_item_at(tx, directory, candidate).map(|item| item.is_some_and(|item| item.local_item_id != id));
            let is_in_cloud = list_children_in_cloud_with_folded_name(tx, directory, &FoldedName::of(candidate, rule)).map(|items| !items.is_empty());
            // A name whose rows cannot be read is taken: the next number is tried.
            is_shown.unwrap_or(true) || is_in_cloud.unwrap_or(true)
        };
        let Some(number) = find_free_number(&make_shown_name(&own_name, extension.as_deref(), None), extension.as_deref(), is_taken) else {
            tracing::warn!("no duplicate number is free in directory {directory} for item {id} of the name {own_name:?}");
            continue;
        };
        let mut row = holder;
        if let Some(cloud) = row.cloud.as_mut() {
            cloud.place = Some(ItemPlace { parent_local_item_id: directory, name: make_shown_name(&own_name, extension.as_deref(), Some(number)) });
        }
        row.duplicate_number = Some(number);
        write_item(tx, &row)?;
    }
    Ok(())
}

/// Which of `holders`, the rows the cloud has under the shown name of `place`, are shown under a
/// number, by where they stand in it (the module's "Which"). Pure.
fn decide_numbered(holders: &[Item], place: &ItemPlace, rule: NameRule) -> Vec<usize> {
    if holders.len() < 2 {
        return Vec::new();
    }
    let is_shown_there = |holder: &Item| holder.local.as_ref().and_then(|local| local.place.as_ref()) == Some(place);
    let is_agreed_there = |holder: &Item| holder.synced_place.as_ref() == Some(place);
    match rule {
        NameRule::NotUnique => {
            let keeper = holders.iter().position(is_shown_there).or_else(|| holders.iter().position(is_agreed_there)).unwrap_or(0);
            (0..holders.len()).filter(|at| *at != keeper).collect()
        }
        NameRule::Unique(_) => {
            // As the plan's `is_moved_here_alone`: the place here is the one to be sent.
            let is_moved_here_alone = |holder: &Item| {
                let local = holder.local.as_ref().and_then(|local| local.place.as_ref());
                local.is_some() && local != holder.synced_place.as_ref() && cloud_place(holder) == holder.synced_place.as_ref()
            };
            let asked: Vec<usize> = (0..holders.len()).filter(|at| !is_moved_here_alone(&holders[*at])).collect();
            let own_name = |at: usize| holders[at].cloud_own_name.as_deref();
            let shown_name = |at: usize| cloud_place(&holders[at]).map(|held| held.name.as_os_str());
            let fold = |at: usize| own_name(at).map(|name| FoldedName::of(std::ffi::OsStr::new(name), rule));
            let are_two_own_names = |first: usize, second: usize| fold(first) != fold(second) || (own_name(first) != own_name(second) && shown_name(first) == shown_name(second));
            let are_all_two = asked.iter().enumerate().all(|(index, first)| asked[index + 1..].iter().all(|second| are_two_own_names(*first, *second)));
            if asked.len() < 2 || asked.iter().any(|at| own_name(*at).is_none()) || !are_all_two {
                return Vec::new();
            }
            let rank = |at: &usize| {
                let holder = &holders[*at];
                let shown = holder.cloud.as_ref().and_then(|cloud| cloud.place.as_ref()).map(|place| place.name.as_os_str());
                let is_under_own_name = holder.cloud_own_name.as_deref().is_some_and(|own| shown == Some(std::ffi::OsStr::new(own)));
                let standing = if is_under_own_name {
                    0
                } else if holder.duplicate_number.is_none() {
                    1
                } else {
                    2
                };
                (standing, !is_shown_there(holder), !is_agreed_there(holder), holder.local_item_id)
            };
            let Some(keeper) = asked.iter().copied().min_by_key(rank) else { return Vec::new() };
            asked.into_iter().filter(|at| *at != keeper).collect()
        }
    }
}
