//! Which addresses Graph gives out need a token of the SharePoint host they are on.
//!
//! A download address and an upload session's carry their own authorisation, `tempauth` in the
//! query, and get no token. From 2027-04-01 Microsoft leaves it out for work and school accounts,
//! whose files, a person's own OneDrive too, are on their organization's SharePoint hosts: the
//! address is then to be asked with a token for its host. A personal account's addresses are on
//! other hosts and stay as they are.
//!
//! **State owned:** none.
//!
//! **Tested without the rest:**
// test: a_sharepoint_address_without_its_own_authorisation_needs_a_token_of_its_host

use url::Url;

/// SharePoint's hosts of the worldwide cloud, the one whose Graph is asked: `contoso.sharepoint.com`
/// and `contoso-my.sharepoint.com`.
const SITE_HOSTS: &str = ".sharepoint.com";

/// The SharePoint host a request to `address` needs a token of. `None` for one that carries its
/// own authorisation, for any other host, and over anything but https.
pub(super) fn find_site_to_authorise(address: &Url) -> Option<String> {
    let host = address.host_str().filter(|host| host.ends_with(SITE_HOSTS))?;
    let carries_its_own = address.query_pairs().any(|(name, _)| name.eq_ignore_ascii_case("tempauth"));
    (address.scheme() == "https" && !carries_its_own).then(|| host.to_owned())
}

#[cfg(test)]
mod tests;
