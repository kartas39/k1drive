//! OneDrive: everything that talks to Microsoft Graph, and Microsoft's sign-in values.
//!
//! What the crate offers, by module:
//!
//! - Microsoft's sign-in values, in [`sign_in`]: where an app registration signs in, the
//!   scopes of each access mode, the host of the redirect. The sign-in itself is
//!   `konedrive-oauth`'s.
//! - The drive API, in [`drive`]: [`drive::DriveClient`], its items, its errors, the
//!   change notifications.
//! - QuickXorHash, in [`quickxor`].
//!
//! The account's transfer pool and whether the service answers are `konedrive-cloud`'s; the
//! client reports into them.

pub mod drive;
pub mod quickxor;
pub mod sign_in;
