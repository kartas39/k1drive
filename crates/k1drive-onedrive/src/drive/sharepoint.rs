//! The SharePoint sites an account reaches and the document libraries in each (#70): the sites
//! its person follows (`GET /me/followedSites`), the sites a search finds (`GET /sites?search=`)
//! a site's libraries (`GET /sites/{id}/drives`), and the library an address from the browser is in
//! (`GET /sites/{host}:/{path}`). Each library is a drive, which a client
//! for its id reaches ([`DriveAddress::ById`](super::DriveAddress::ById)).
//!
//! They need the consent to reach all files (`sign_in::ALL_FILES_SCOPES`, which asks for
//! `Sites.Read.All` too), and a work or school account: Graph refuses them to a personal one.
//!
//! **State owned:** none.
//!
//! **Tested without the rest:**
// test: the_sites_followed_are_read_page_after_page
// test: a_search_for_sites_sends_what_was_typed_as_one_value
// test: a_sites_libraries_are_its_drives_that_are_document_libraries
// test: the_library_of_an_address_is_found_in_its_site_or_a_subsite
// test: an_address_in_no_library_names_none
// test: an_address_is_read_as_its_host_and_its_folders
// test: a_list_that_goes_on_is_cut_and_says_so
// test: a_refusal_to_list_sites_is_told_with_its_status

use serde::de::DeserializeOwned;
use serde::Deserialize;
use url::Url;

use k1drive_cloud::DriveId;

use super::{DriveClient, DriveError};

/// How many pages of one list are read at most: a search in a large organization may find
/// thousands of sites, and the person types more of the name instead. A guess.
const PAGES: usize = 10;

/// A SharePoint site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// Graph's id of the site: the host and two GUIDs, with commas between them.
    pub id: String,
    /// What the site is called; its address where it has no name.
    pub name: String,
    pub web_url: String,
}

/// A document library of a site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    /// The library's drive.
    pub drive: DriveId,
    pub name: String,
    pub web_url: String,
}

/// A list as far as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found<T> {
    pub entries: Vec<T>,
    /// Whether the list goes on after the entries read.
    pub is_cut: bool,
}

#[derive(Deserialize)]
struct Page<T> {
    value: Vec<T>,
    #[serde(rename = "@odata.nextLink")]
    next_link: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SiteBody {
    id: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryBody {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    drive_type: Option<String>,
}

/// Graph's `driveType` of a SharePoint document library; `business` and `personal` are a
/// person's own OneDrive.
const DOCUMENT_LIBRARY: &str = "documentLibrary";

impl DriveClient {
    /// The sites the account's person follows.
    pub async fn followed_sites(&self) -> Result<Found<Site>, DriveError> {
        self.sites(self.route("me/followedSites")?).await
    }

    /// The sites `text` finds among those the account reaches.
    pub async fn search_sites(&self, text: &str) -> Result<Found<Site>, DriveError> {
        let mut url = self.route("sites")?;
        url.query_pairs_mut().append_pair("search", text);
        self.sites(url).await
    }

    /// The document libraries of the site with this id.
    pub async fn site_libraries(&self, site: &str) -> Result<Found<Library>, DriveError> {
        let mut url = self.route("sites/")?;
        url.path_segments_mut()
            .map_err(|()| DriveError::Failed("the Graph base URL cannot take a path".into()))?
            .pop_if_empty()
            .extend([site, "drives"]);
        let found = self.pages::<LibraryBody>(url).await?;
        let entries = found.entries.into_iter().filter(|drive| drive.drive_type.as_deref() == Some(DOCUMENT_LIBRARY)).filter_map(|drive| {
            let web_url = drive.web_url.unwrap_or_default();
            Some(Library { drive: DriveId::new(drive.id)?, name: first_of([drive.name], &web_url), web_url })
        });
        Ok(Found { entries: entries.collect(), is_cut: found.is_cut })
    }

    /// The library that `address` is in or is, with its site: an address as the browser shows
    /// it, of the library, or of a page, a folder or a file in it. `None` when no library the
    /// account reaches is there, and for an address that is no page of a site.
    ///
    /// Which of the address's folders are sites and which is the library it does not say: the
    /// site named first is asked, then each subsite below it while there is one.
    pub async fn library_at(&self, address: &str) -> Result<Option<(Site, Library)>, DriveError> {
        let Some(address) = PageAddress::parse(address) else { return Ok(None) };
        let first = match address.folders.first().map(|folder| folder.to_lowercase()) {
            Some(collection) if ["sites", "teams"].contains(&collection.as_str()) => 2,
            _ => 0,
        };
        for depth in first..address.folders.len() {
            let site = match self.site_at(&address.host, &address.folders[..depth]).await {
                Ok(site) => site,
                Err(DriveError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let libraries = self.site_libraries(&site.id).await?.entries;
            if let Some(library) = libraries.into_iter().find(|library| PageAddress::parse(&library.web_url).is_some_and(|library| library.holds(&address))) {
                return Ok(Some((site, library)));
            }
        }
        Ok(None)
    }

    /// The site at `folders` under `host`; the host's own with none.
    async fn site_at(&self, host: &str, folders: &[String]) -> Result<Site, DriveError> {
        let mut url = self.route("sites/")?;
        {
            let mut segments = url.path_segments_mut().map_err(|()| DriveError::Failed("the Graph base URL cannot take a path".into()))?;
            segments.pop_if_empty();
            match folders.is_empty() {
                true => segments.push(host),
                false => segments.push(&format!("{host}:")).extend(folders),
            };
        }
        Ok(Self::site_of(self.get_json(url).await?))
    }

    fn site_of(site: SiteBody) -> Site {
        let web_url = site.web_url.unwrap_or_default();
        Site { id: site.id, name: first_of([site.display_name, site.name], &web_url), web_url }
    }

    async fn sites(&self, url: Url) -> Result<Found<Site>, DriveError> {
        let found = self.pages::<SiteBody>(url).await?;
        Ok(Found { entries: found.entries.into_iter().map(Self::site_of).collect(), is_cut: found.is_cut })
    }

    /// The list at `url`, its pages followed on Graph's host alone, [`PAGES`] of them at most.
    async fn pages<T: DeserializeOwned>(&self, url: Url) -> Result<Found<T>, DriveError> {
        let mut entries = Vec::new();
        let mut next = Some(url);
        for _ in 0..PAGES {
            let Some(url) = next.take() else { break };
            let page: Page<T> = self.get_json(url).await?;
            entries.extend(page.value);
            next = page.next_link.map(|link| self.same_host(&link)).transpose()?;
        }
        Ok(Found { entries, is_cut: next.is_some() })
    }
}

/// The address of a page of SharePoint: its host, and the folders after it as they are named.
#[derive(Debug, PartialEq, Eq)]
struct PageAddress {
    host: String,
    folders: Vec<String>,
}

impl PageAddress {
    /// `None` for what is no web address with a host.
    fn parse(address: &str) -> Option<Self> {
        let url = Url::parse(address.trim()).ok().filter(|url| ["http", "https"].contains(&url.scheme()))?;
        let host = url.host_str()?.to_lowercase();
        let folders = url.path_segments()?.filter(|folder| !folder.is_empty());
        let folders = folders.map(decode_segment).collect();
        Some(Self { host, folders })
    }

    /// Whether `other` is this page or below it. SharePoint's addresses are the same in any case.
    fn holds(&self, other: &Self) -> bool {
        let is_same = |(mine, others): (&String, &String)| mine.to_lowercase() == others.to_lowercase();
        self.host == other.host && self.folders.len() <= other.folders.len() && self.folders.iter().zip(&other.folders).all(is_same)
    }
}

/// One segment of an address's path as the name it stands for. A form's value is decoded the
/// same way but for `+`, which is a space there, and `&`, which ends it.
fn decode_segment(segment: &str) -> String {
    let value = format!("v={}", segment.replace('+', "%2B").replace('&', "%26"));
    url::form_urlencoded::parse(value.as_bytes()).next().map(|(_, name)| name.into_owned()).unwrap_or_default()
}

/// The first of `names` that says anything, else `otherwise`.
fn first_of<const N: usize>(names: [Option<String>; N], otherwise: &str) -> String {
    names.into_iter().flatten().find(|name| !name.is_empty()).unwrap_or_else(|| otherwise.to_owned())
}

#[cfg(test)]
mod tests;
