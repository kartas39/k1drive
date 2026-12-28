//! What a service's sign-in asks for in each access mode, and how it reads what a token was
//! granted ([`AccessScopes`]): the service's values, which the token manager and the sign-in
//! are given.
//!
//! **Tested without the rest:** the scope of each mode and grant, over a service of each kind;
//! the values themselves are the service's, which its own tests read (`k1drive-onedrive`'s
//! `sign_in` for Microsoft's).
// test: a_refresh_asks_a_wider_scope_only_where_the_grant_has_it
// test: a_read_only_account_granted_only_to_change_files_asks_for_that
// test: a_scope_no_longer_allowed_gives_way_to_the_next_narrower_one

/// A service's scopes and its reading of a granted scope. A read-only account asks for
/// `read_only` at every refresh, so that its tokens cannot write whatever its grant is.
#[derive(Debug)]
pub struct AccessScopes {
    /// What a read-only account asks for.
    pub read_only: &'static str,
    /// What a read-write account asks for.
    pub read_write: &'static str,
    /// Whether a token valid for a scope may change files.
    pub grants_writes: fn(&str) -> bool,
    /// Whether a grant lets the account ask for `read_only`. A grant to change files may not: a
    /// permission that was never consented is refused, and `Files.Read.All` is one of its own
    /// beside `Files.ReadWrite.All`.
    pub grants_reads: fn(&str) -> bool,
    /// Whether a token valid for a scope can change nothing at all.
    pub is_read_only: fn(&str) -> bool,
    /// What each mode asks for with the consent to reach all files the person can open;
    /// `None` for a service whose scopes reach them already.
    pub all_files: Option<ConsentScopes>,
    /// What each mode asks for with the consent to find the organization's libraries, which has
    /// the consent to reach all files in it; `None` for a service that has none.
    pub libraries: Option<ConsentScopes>,
}

/// The consents beyond its mode's scope that an account's grant has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GivenConsent {
    /// None.
    None,
    /// To reach all files the person can open.
    AllFiles,
    /// To reach all files, and to find the organization's libraries.
    Libraries,
}

/// The scopes of a consent beyond the mode's scope, by mode, and the reading of a granted scope
/// for it.
#[derive(Debug)]
pub struct ConsentScopes {
    /// What a read-only account with the consent asks for.
    pub read_only: &'static str,
    /// What a read-write account with the consent asks for.
    pub read_write: &'static str,
    /// Whether a token valid for a scope (the first argument) has the consent for the mode the
    /// second says (`true`: read-write).
    pub is_granted: fn(&str, bool) -> bool,
}

impl ConsentScopes {
    /// What an account with the consent asks for in its mode: `read_write` says whether it is
    /// read-write.
    pub fn for_mode(&self, read_write: bool) -> &'static str {
        if read_write {
            self.read_write
        } else {
            self.read_only
        }
    }
}

impl AccessScopes {
    /// The scope an account signs in with: `read_write` says whether its mode is read-write.
    pub fn for_mode(&self, read_write: bool) -> &'static str {
        if read_write {
            self.read_write
        } else {
            self.read_only
        }
    }

    /// The scope an account refreshes with, whose grant is `granted`: its mode's, with the consent
    /// the grant has, `given`, and never one it has not: a refresh that asks what was never
    /// consented is refused. So a read-only account that was granted only to change files asks for
    /// that, and its mode keeps it from it.
    pub fn for_grant(&self, read_write: bool, given: GivenConsent, granted: &str) -> &'static str {
        if !read_write && !(self.grants_reads)(granted) && (self.grants_writes)(granted) {
            return self.read_write;
        }
        let consent = match given {
            GivenConsent::None => None,
            GivenConsent::AllFiles => self.all_files.as_ref(),
            GivenConsent::Libraries => self.libraries.as_ref(),
        };
        consent.map_or_else(|| self.for_mode(read_write), |consent| consent.for_mode(read_write))
    }

    /// What an account signed in with a grant of `granted` asks for in its mode, read-write where
    /// `read_write` says so and the grant changes files; `None` where the grant is of no use to it.
    pub fn for_sign_in(&self, read_write: bool, granted: &str) -> Option<&'static str> {
        let grants_writes = (self.grants_writes)(granted);
        ((self.grants_reads)(granted) || grants_writes).then(|| self.for_grant(read_write && grants_writes, GivenConsent::None, granted))
    }

    /// What to ask for where `asked`, one of these scopes, is no longer allowed: without the
    /// consent to find libraries, then without the one to reach all files, then to read alone.
    /// `None` for the scope that only reads, which nothing is narrower than.
    pub fn narrower(&self, asked: &str) -> Option<&'static str> {
        let consent = |of: &Option<ConsentScopes>, read_write| of.as_ref().map(|consent| consent.for_mode(read_write));
        [false, true].into_iter().find_map(|read_write| {
            let mode = self.for_mode(read_write);
            let all_files = consent(&self.all_files, read_write);
            if consent(&self.libraries, read_write) == Some(asked) {
                Some(all_files.unwrap_or(mode))
            } else if all_files == Some(asked) {
                Some(mode)
            } else {
                (read_write && asked == self.read_write).then_some(self.read_only)
            }
        })
    }
}

#[cfg(test)]
mod tests;
