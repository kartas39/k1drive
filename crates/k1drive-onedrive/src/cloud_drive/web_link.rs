//! A OneNote notebook's web link (`docs/design/cloud-services.md` §6.4). Graph gives a notebook
//! as a package: a directory of the notebook's own files, which the folder does not show. Beside
//! it [`OneDrive`](super::OneDrive) gives a second item, the notebook's web link: a file shown as
//! `<name>.onenote.html` that opens the notebook in OneNote for the web. The link's id is made of
//! the notebook's ([`link_id_of`]); an id says which of the two it names ([`named`]), and each
//! operation on a link is done on its notebook. Its state is made of the notebook's
//! ([`link_state_of`]).
//!
//! **State owned:** none: pure functions.
//!
//! **Tested without the rest:**
// test: a_notebook_of_ones_own_has_a_link_and_no_other_item_has
// test: a_links_id_names_its_notebook_and_a_graph_id_names_itself
// test: a_links_state_is_its_notebooks_page_as_a_file_beside_it

use k1drive_cloud::{CloudItemId, CloudItemKind, CloudItemState, Placement, SkipReason};

use crate::drive::{DriveItem, PackageFacet};
use crate::quickxor::QuickXor;

/// The extension a notebook's link is shown under, after the notebook's name.
pub(crate) const EXTENSION: &str = ".onenote.html";

/// What a link's id adds to its notebook's: Graph's ids hold no `#`.
const LINK_ID_SUFFIX: &str = "#link";

/// What an id of this drive names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NamedItem<'a> {
    /// An item of Graph's, by Graph's id.
    Graph(&'a str),
    /// The web link of the notebook whose Graph id is `notebook`.
    NotebookLink { notebook: &'a str },
}

/// What `item` names.
pub(crate) fn named(item: &CloudItemId) -> NamedItem<'_> {
    match item.as_str().strip_suffix(LINK_ID_SUFFIX).filter(|notebook| !notebook.is_empty()) {
        Some(notebook) => NamedItem::NotebookLink { notebook },
        None => NamedItem::Graph(item.as_str()),
    }
}

/// The id of the web link of the notebook `notebook`.
pub(crate) fn link_id_of(notebook: &str) -> CloudItemId {
    CloudItemId::new(format!("{notebook}{LINK_ID_SUFFIX}"))
}

/// Whether `item` is a OneNote notebook of the drive's own, which has a link: a package of the
/// type `oneNote`, not one shared with the account (`remoteItem`), which the folder does not
/// show yet.
pub(crate) fn has_link(item: &DriveItem) -> bool {
    item.remote_item.is_none() && item.package.as_ref().is_some_and(PackageFacet::is_one_note)
}

/// The state of the link of `notebook`, whose own state is `state`: a file beside it, of its
/// name, its parent, its tag and its time, whose content is a web link to its page, hashed by
/// QuickXorHash, shown under [`EXTENSION`]; not placed when Graph gave no page.
pub(crate) fn link_state_of(state: &CloudItemState, notebook: &DriveItem) -> CloudItemState {
    let page = notebook.web_url.as_deref().filter(|page| !page.is_empty());
    let mut link = state.clone();
    link.item.item_id = link_id_of(&notebook.id);
    link.kind = CloudItemKind::File;
    link.content = Some(k1drive_cloud::web_link::content_of(page.unwrap_or_default(), notebook.mtime(), &mut QuickXor::new()));
    link.placement = match page {
        Some(_) => Placement::Placed,
        None => Placement::Skipped(SkipReason::Unsupported),
    };
    link.child_count = None;
    link.web_link_extension = Some(EXTENSION.into());
    link
}

#[cfg(test)]
mod tests;
