//! Microsoft's sign-in values: where an app registration signs in ([`Endpoints`]), what
//! each access mode asks for and what a granted scope says ([`ACCESS_SCOPES`]), and the
//! host the redirect names ([`REDIRECT_HOST`]). The sign-in itself is `k1drive-oauth`'s.
//!
//! **Tested without the rest:** the authority of each kind of tenant, the scope of each mode,
//! the reading of a granted scope, and the token requests going to the tenant's endpoint.
// test: each_tenant_has_its_own_authority
// test: each_mode_asks_for_its_own_scope
// test: granted_scopes_are_read_by_permission
// test: what_a_grant_reaches_is_read_from_the_wider_permissions_of_the_mode
// test: a_library_asks_for_all_files_and_nothing_narrower
// test: token_requests_go_to_the_tenants_endpoint

use k1drive_oauth::access_scopes::{AccessScopes, ConsentScopes};
use k1drive_oauth::oauth_client::{AuthorizationParameters, OAuthEndpoints};
use url::Url;

/// The host the redirect of a sign-in names, on the loopback listener's port: what a person's
/// own app registration lists ([app-registration.md](../../../docs/app-registration.md)).
/// Entra matches the host, so it never changes.
pub const REDIRECT_HOST: &str = "http://localhost";

/// Microsoft's scopes and its reading of a granted one, as the token manager and the sign-in
/// take them.
///
/// A read-only account asks for `Files.Read` at every refresh, so that where the person allowed
/// that permission its access tokens cannot write, even when they allowed more: the token holds
/// it, not only the code. `k1drive-write-test` checks that a token refreshed after the switch back
/// cannot write. `Files.Read` is no part of `Files.ReadWrite` to Microsoft: an account that allowed
/// the second alone, as one added for two-way sync did, may be refused the first, and reads with
/// the second (`TokenManager`'s `instead_of_reading`), its mode keeping it from writing.
pub static ACCESS_SCOPES: AccessScopes = AccessScopes {
    read_only: SCOPES,
    read_write: READ_WRITE_SCOPES,
    grants_writes,
    grants_reads: |_| true,
    is_read_only,
    all_files: Some(ConsentScopes { read_only: ALL_FILES_SCOPES, read_write: ALL_FILES_READ_WRITE_SCOPES, is_granted: is_all_files_granted }),
};

/// The scopes of an account whose drive is a SharePoint library (#70): its files are reached with
/// `.All` alone ([`ALL_FILES_SCOPES`]), so each mode asks for that from the start and there is no
/// consent beyond it. Where `Files.Read.All` is not allowed any more nothing narrower is of use:
/// the account is signed out, rather than left with a token the library refuses.
pub static LIBRARY_ACCESS_SCOPES: AccessScopes = AccessScopes {
    read_only: ALL_FILES_SCOPES,
    read_write: ALL_FILES_READ_WRITE_SCOPES,
    grants_writes: |scope| has_permission(scope, "Files.ReadWrite.All"),
    grants_reads: |scope| has_permission(scope, "Files.Read.All"),
    is_read_only,
    all_files: None,
};

/// What a sign-in that finds a SharePoint library to add asks for (#70), and whether a grant is
/// enough to find one and sync it: `Sites.Read.All`, beside what an account of a library asks for.
pub static LIBRARY_SEARCH_SCOPES: ConsentScopes =
    ConsentScopes { read_only: LIBRARY_SEARCH, read_write: LIBRARY_SEARCH_READ_WRITE, is_granted: finds_libraries };

/// Microsoft's own parameters of its authorization address: the code comes back in the query
/// (`response_mode=query`); a sign-in that is not pinned offers the account picker
/// (`prompt=select_account`), a pinned one asks for the account's password again
/// (`prompt=login`).
pub const AUTHORIZATION_PARAMETERS: AuthorizationParameters =
    AuthorizationParameters { every: &[("response_mode", "query")], picker: &[("prompt", "select_account")], pinned: &[("prompt", "login")] };

/// What a read-only account asks for: reading its files, its profile, and a refresh token.
pub const SCOPES: &str = "Files.Read User.Read offline_access";

/// What a read-write account asks for: changing its files too.
pub const READ_WRITE_SCOPES: &str = "Files.ReadWrite User.Read offline_access";

/// What a read-only account with the consent to reach all files asks for: every file the
/// person can open, folders shared with them and their organization's libraries.
///
/// A personal account reaches the folders shared with it with `Files.Read` or `Files.ReadWrite`,
/// as Microsoft's permissions reference says; a work or school account needs `.All`: without it a
/// library's drive, its files and its delta answer `403 accessDenied` (measured on a test tenant,
/// 2026-12-18). The ordinary sign-in does not ask for `.All`, which is a consent of its own: the
/// policy a new tenant has by default (`microsoft-user-default-recommended`, in Entra's "Manage
/// app consent policies") lets users consent to delegated permissions but `Files.Read.All`,
/// `Files.ReadWrite.All`, `Sites.Read.All` and `Sites.ReadWrite.All`. An ordinary employee asked
/// for them gets no consent page, only a request for an administrator's approval where the tenant
/// has one, and so could not sign in at all.
pub const ALL_FILES_SCOPES: &str = "Files.Read.All User.Read offline_access";

/// What a read-write account with the consent to reach all files asks for.
pub const ALL_FILES_READ_WRITE_SCOPES: &str = "Files.ReadWrite.All User.Read offline_access";

/// What the sign-in of a library that is to be read-only asks for:
/// `Sites.Read.All`, beside what reaches every file. It finds the SharePoint sites the person
/// follows or searches for, and the document libraries in them (#70): with `Files.Read.All` alone,
/// a work account's `me/followedSites` and `sites?search=` answer `403 accessDenied`, and a site's
/// `drives` an empty list, as if it had none (measured on a test tenant, 2026-12-18). Asked for only
/// as a library is added: one that was added is a drive, reached with
/// [`ALL_FILES_SCOPES`] alone, as shared folders are.
const LIBRARY_SEARCH: &str = "Files.Read.All Sites.Read.All User.Read offline_access";

/// What the sign-in of a library that is to be synced both ways asks for.
const LIBRARY_SEARCH_READ_WRITE: &str = "Files.ReadWrite.All Sites.Read.All User.Read offline_access";

/// Whether a token valid for `scope` has the consent to reach all files for the mode
/// `read_write` says: it names the mode's own `Files` permission with `.All`, in any case, with or
/// without the resource. That one, not a wider one: every refresh asks for it once given, and a
/// permission never consented, `Files.Read.All` where only `Files.ReadWrite.All` was, is
/// refused. So a read-only account granted `Files.ReadWrite.All`
/// alone has not given it, nor a read-write one granted `Files.Read.All` alone.
pub fn is_all_files_granted(scope: &str, read_write: bool) -> bool {
    has_permission(scope, if read_write { "Files.ReadWrite.All" } else { "Files.Read.All" })
}

/// Whether a token valid for `scope` finds libraries, and can sync one read-write where `read_write`
/// says so. One that may change every file reads them too, whatever a refresh has to ask for then.
fn finds_libraries(scope: &str, read_write: bool) -> bool {
    has_permission(scope, "Sites.Read.All") && (has_permission(scope, "Files.ReadWrite.All") || !read_write && has_permission(scope, "Files.Read.All"))
}

fn has_permission(scope: &str, wanted: &str) -> bool {
    permissions(scope).any(|p| p.eq_ignore_ascii_case(wanted))
}

/// The permissions a token response's `scope` names, without the resource: Microsoft may
/// spell one `Files.Read` or `https://graph.microsoft.com/Files.Read`.
fn permissions(scope: &str) -> impl Iterator<Item = &str> {
    scope.split_whitespace().map(|one| one.rsplit('/').next().unwrap_or(one))
}

/// Whether a token valid for `scope` may change files: it carries `Files.ReadWrite` (or
/// `Files.ReadWrite.All`), in any case.
pub fn grants_writes(scope: &str) -> bool {
    permissions(scope).any(|p| p.eq_ignore_ascii_case("Files.ReadWrite") || p.eq_ignore_ascii_case("Files.ReadWrite.All"))
}

/// Whether a token valid for `scope` can change nothing: none of its permissions writes,
/// manages or fully controls anything. Wider than [`grants_writes`] on purpose — the read-only
/// token `TokenExport.ReadOnly` hands out must not carry `Sites.ReadWrite.All` either.
pub fn is_read_only(scope: &str) -> bool {
    !permissions(scope).any(|p| {
        let p = p.to_ascii_lowercase();
        p.contains("write") || p.contains("manage") || p.contains("fullcontrol")
    })
}

/// Base URLs, both ending in `/`. Tests point them at a mock server.
#[derive(Debug, Clone)]
pub struct Endpoints {
    /// `https://login.microsoftonline.com/`: the base of Microsoft's sign-in addresses, each
    /// under a tenant ([`authority`](Self::authority)).
    pub login: Url,
    /// `https://graph.microsoft.com/v1.0/`
    pub graph: Url,
}

impl Endpoints {
    pub fn microsoft() -> Self {
        Self {
            login: Url::parse("https://login.microsoftonline.com/").unwrap(),
            graph: Url::parse("https://graph.microsoft.com/v1.0/").unwrap(),
        }
    }

    /// `<login>/<tenant>/oauth2/v2.0/`, where an app registration signs in: `tenant` is
    /// `common`, `organizations`, `consumers`, a tenant ID or a domain. It is pushed as one
    /// encoded path segment, so whatever it holds cannot change the rest of the address;
    /// Microsoft refuses a tenant it does not know.
    pub fn authority(&self, tenant: &str) -> Url {
        let mut url = self.login.clone();
        url.path_segments_mut()
            .expect("an http address has a path")
            .pop_if_empty()
            .push(tenant)
            .extend(["oauth2", "v2.0", ""]);
        url
    }

    /// The sign-in's endpoints under `tenant`'s [`authority`](Self::authority): `authorize`,
    /// `token` and `devicecode`.
    pub fn oauth_endpoints(&self, tenant: &str) -> OAuthEndpoints {
        let authority = self.authority(tenant);
        let under = |endpoint: &str| authority.join(endpoint).expect("an endpoint's name is a relative address");
        OAuthEndpoints {
            issuer: "Microsoft",
            authorization: under("authorize"),
            token: under("token"),
            device_authorization: Some(under("devicecode")),
            parameters: AUTHORIZATION_PARAMETERS,
            refresh_names_scope: true,
        }
    }
}

#[cfg(test)]
mod tests;
