//! Google's sign-in values: where an app registration signs in ([`Endpoints`]), what each
//! access mode asks for and what a granted scope says ([`ACCESS_SCOPES`]), the host the
//! redirect names ([`REDIRECT_HOST`]) and the parameters of the authorization address
//! ([`AUTHORIZATION_PARAMETERS`]). The sign-in itself is `k1drive-oauth`'s; Google takes only
//! the person's own app registration, with its client secret, and offers no device code for
//! the drive's scopes.
//!
//! **Why the person's own app** (Google's pages, read 2026-12-15). The scope that reaches every
//! file, `…/auth/drive`, is restricted, as are `drive.readonly` and `drive.metadata.readonly`;
//! `drive.file`, which reaches only the files the app made or was given, is not. An app for
//! everyone with a restricted scope needs Google's verification, with "an annual security
//! assessment from an independent, third-party assessor". It is not needed "if you are the only
//! user of your app or if your app is used by only a few users, all of whom are known personally
//! to you".
//!
//! **The client secret** goes with the code exchange and every refresh. Google lists it as
//! optional for a desktop client, but a refresh without it is refused (`invalid_request`,
//! "client_secret is missing", measured on the test account, 2026-12-15).
//!
//! **Tested without the rest:** the scope of each mode, the reading of a granted scope, and the
//! addresses a sign-in goes to.
// test: each_mode_asks_for_its_own_scope
// test: granted_scopes_are_read_by_their_whole_name
// test: a_sign_in_goes_to_googles_addresses_with_no_device_code

use k1drive_oauth::access_scopes::AccessScopes;
use k1drive_oauth::oauth_client::{AuthorizationParameters, OAuthEndpoints};
use url::Url;

/// The host the redirect of a sign-in names, on the loopback listener's port: the form Google
/// recommends for desktop apps on Linux. A client of the type "Desktop app" takes it with any
/// port, none registered (measured on the test account, 2026-12-15).
pub const REDIRECT_HOST: &str = "http://127.0.0.1";

/// Google's scopes and its reading of a granted one, as the token manager and the sign-in
/// take them. No consent of its own reaches all files: Drive's scopes reach every file the
/// person can open already.
pub static ACCESS_SCOPES: AccessScopes =
    AccessScopes { read_only: READ_ONLY_SCOPE, read_write: READ_WRITE_SCOPE, grants_writes, grants_reads: |_| true, is_read_only, all_files: None, libraries: None };

/// What a read-only account asks for: every file of the drive, read.
pub const READ_ONLY_SCOPE: &str = "https://www.googleapis.com/auth/drive.readonly";

/// What a read-write account asks for: every file of the drive, read and changed.
pub const READ_WRITE_SCOPE: &str = "https://www.googleapis.com/auth/drive";

/// Google's own parameters of its authorization address: a sign-in that is not pinned offers
/// the account picker (`prompt=select_account`); a pinned one has the account's name filled in
/// (`login_hint`, which `k1drive-oauth` adds), and nothing more. Google's page for desktop
/// apps says "refresh tokens are always returned for installed applications"; `prompt` and
/// `access_type=offline` are from its page for web-server apps, the same endpoint. The sign-in
/// measured on the test account, 2026-12-15, gave a refresh token without `access_type=offline`
/// and `prompt=consent`, so neither is sent.
pub const AUTHORIZATION_PARAMETERS: AuthorizationParameters = AuthorizationParameters { every: &[], picker: &[("prompt", "select_account")], pinned: &[] };

/// Whether a token valid for `scope` may change files: it holds the whole drive's scope.
pub fn grants_writes(scope: &str) -> bool {
    scope.split_whitespace().any(|one| one == READ_WRITE_SCOPE)
}

/// Whether a token valid for `scope` can change nothing: every scope it holds is a read-only
/// one (`….readonly`), or an identity's (`openid`, `email`, `profile` and their addresses).
pub fn is_read_only(scope: &str) -> bool {
    scope.split_whitespace().all(|one| {
        one.ends_with(".readonly") || matches!(one, "openid" | "email" | "profile") || one.ends_with("/auth/userinfo.email") || one.ends_with("/auth/userinfo.profile")
    })
}

/// Base addresses, each ending in `/` but the two sign-in addresses. Tests point them at a
/// mock server.
#[derive(Debug, Clone)]
pub struct Endpoints {
    /// `https://accounts.google.com/o/oauth2/v2/auth`: the authorization address.
    pub authorization: Url,
    /// `https://oauth2.googleapis.com/token`: the token endpoint.
    pub token: Url,
    /// `https://www.googleapis.com/`: the base of the Drive API (`drive/v3/…`) and of its
    /// uploads (`upload/drive/v3/…`).
    pub api: Url,
}

impl Endpoints {
    pub fn google() -> Self {
        Self {
            authorization: Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap(),
            token: Url::parse("https://oauth2.googleapis.com/token").unwrap(),
            api: Url::parse("https://www.googleapis.com/").unwrap(),
        }
    }

    /// The sign-in's endpoints: no device code is offered, and a refresh names no scope: one that
    /// names `drive.readonly` narrows nothing, as Google granted such a refresh the whole `drive`
    /// scope, and a folder was made with its token (measured on the test account, 2026-12-20). So
    /// a token granted `drive` stays one after a switch to read-only (limitations log F311), and
    /// the code alone holds the writes.
    pub fn oauth_endpoints(&self) -> OAuthEndpoints {
        OAuthEndpoints {
            issuer: "Google",
            authorization: self.authorization.clone(),
            token: self.token.clone(),
            device_authorization: None,
            parameters: AUTHORIZATION_PARAMETERS,
            refresh_names_scope: false,
        }
    }
}

#[cfg(test)]
mod tests;
