//! Whether an item of the cloud has a place in the folder: what its service says of it
//! (`CloudItemState::placement`, the implementation's to decide), then the folder's own rules
//! of an id and a name, which are the same whatever the service.
//!
//! **State owned:** none.
//!
//! **Answers for:** an id that could name something else (`usable_id`), a name no directory
//! entry can have (`check_directory_entry_name`), and a name the folder keeps for itself
//! (`folder::reserved_name::reserved`): each keeps the item out of the folder, after the service's own
//! reason when it gives one. A name longer than Linux takes is no reason: the folder shows it
//! shortened (`k1drive_tree::make_shown_name`). One exception is the store's, which alone knows
//! it: a temporary name of an exchange of names this folder made is written as placed
//! (`is_at_temporary_name` in the store), and every other reserved name keeps the item out.
//!
//! **Tested without the rest**, a case each, and a listing of the fake OneDrive into the rows:
// test: the_folders_reasons_are_added_to_the_services_own
// test: an_id_that_cannot_be_a_file_name_is_not_placed
// test: a_long_name_is_placed_and_the_rest_is_asked_of_it_whole
// test: the_root_and_a_removal_are_left_as_the_service_said_them
// test: a_notebook_the_fake_onedrive_lists_is_one_file_with_what_is_in_it_below
// test: the_rows_of_items_say_what_the_fake_onedrive_has_after_a_full_listing_and_after_its_changes


use k1drive_fs::directory_entry_name::{check_directory_entry_name, DirectoryEntryNameProblem};
use k1drive_tree::{usable_id, CloudChange, CloudItemState, Placement, SkipReason};

/// `change` with the folder's placement of its item: the root and a removal as they are.
pub(crate) fn place_in_folder(change: CloudChange) -> CloudChange {
    match change {
        CloudChange::Present(state) => CloudChange::Present(CloudItemState { placement: decide_placement(&state), ..state }),
        other => other,
    }
}

/// Where `state` stands in the folder. The first that holds: an id the folder cannot take;
/// the service's own reason; a name no directory entry can have, a web link's with its
/// extension, as the folder shows it but for its length; a name the folder keeps for itself.
/// Placed otherwise. The name is asked whole: a `/` in the middle of a long one would go when
/// it is shortened.
fn decide_placement(state: &CloudItemState) -> Placement {
    let whole = format!("{}{}", state.name, state.web_link_extension.as_deref().unwrap_or_default());
    let name = std::ffi::OsStr::new(&whole);
    let reason = match state.placement {
        _ if !usable_id(state.item.item_id.as_str()) => SkipReason::Unsupported,
        Placement::Skipped(reason) => reason,
        Placement::Placed => match check_directory_entry_name(name) {
            Err(DirectoryEntryNameProblem::Empty | DirectoryEntryNameProblem::DotOrDotDot | DirectoryEntryNameProblem::Slash | DirectoryEntryNameProblem::Nul) => SkipReason::Unsupported,
            Ok(()) | Err(DirectoryEntryNameProblem::TooLong) if crate::folder::reserved_name::reserved(name) => SkipReason::ReservedName,
            Ok(()) | Err(DirectoryEntryNameProblem::TooLong) => return Placement::Placed,
        },
    };
    Placement::Skipped(reason)
}

#[cfg(test)]
mod tests;
