//! What a token of the account turned out to be: what it may be used for, and the drive it
//! reaches. Both decide whether the account may write, so the account's state takes them in the
//! one change that works that out again ([`AccountService::update_with_mode`]), and in no other:
//! nobody reads a new drive or grant with the refusal from before it.

use super::attempt::Identity;
use super::state::AccountSnapshot;
use super::AccountService;

/// What was seen of a token. What it does not name stays as it was.
#[derive(Default)]
pub(super) struct TokenFacts {
    grant: Option<TokenGrant>,
    /// The drive the token reaches (`GET /me/drive`).
    drive: Option<String>,
}

struct TokenGrant {
    /// What the token may be used for: what it was granted, but never more than was asked for.
    usable: String,
    /// `AccountSnapshot::wider_grant`.
    wider: String,
}

impl TokenFacts {
    /// The token was seen to reach `drive`.
    pub(super) fn with_drive(self, drive: &str) -> Self {
        Self { drive: Some(drive.to_owned()), ..self }
    }

    /// The token was seen to be of `identity`: of its drive, where the sign-in asked for one.
    pub(super) fn with_identity(self, identity: &Identity) -> Self {
        match &identity.drive {
            Some(drive) => self.with_drive(drive.as_str()),
            None => self,
        }
    }

    /// Put into the account's state: within [`AccountService::update_with_mode`] alone.
    pub(super) fn apply(&self, s: &mut AccountSnapshot) {
        if let Some(grant) = &self.grant {
            s.granted_scopes.clone_from(&grant.usable);
            s.wider_grant.clone_from(&grant.wider);
        }
        if let Some(drive) = &self.drive {
            s.live_drive.clone_from(drive);
        }
    }
}

impl AccountService {
    /// A token asked for with `asked` turned out valid for `granted`. A read-only request answered
    /// with a token that can write — consent Microsoft still holds — is logged, shown in
    /// `LastError`, and used to read only; `TokenExport` hands such a token to nobody.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(super) fn read_grant(&self, asked: &str, granted: &str) -> TokenFacts {
        let is_read_only = self.scopes().is_read_only;
        let is_wider = is_read_only(asked) && !is_read_only(granted);
        if is_wider {
            tracing::warn!(
                "account {:?}: a request for {asked:?} was answered with a token valid for {granted:?}; it is used to read only",
                self.id
            );
        }
        let grant = TokenGrant {
            usable: if is_wider { asked } else { granted }.to_owned(),
            wider: if is_wider { granted.to_owned() } else { String::new() },
        };
        TokenFacts { grant: Some(grant), drive: None }
    }

    /// `facts` published with the mode worked out by them, and then kept in `account.json`: the
    /// folder's sending is held before the disk is waited for.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(super) fn take_token_facts(&self, facts: &TokenFacts) {
        self.update_with_mode(|s| facts.apply(s));
        self.save_token_facts(facts);
    }

    /// `facts` kept in `account.json`, which is written only when it says otherwise.
    #[tracing::instrument(parent = &self.span, target = "k1drive_account", level = "error", skip_all)]
    pub(super) fn save_token_facts(&self, facts: &TokenFacts) {
        self.save_cache(|info| {
            if let Some(grant) = &facts.grant {
                info.granted_scopes.clone_from(&grant.usable);
            }
            if let Some(drive) = &facts.drive {
                info.drive_id.clone_from(drive);
            }
        });
    }
}

#[cfg(test)]
mod tests;
