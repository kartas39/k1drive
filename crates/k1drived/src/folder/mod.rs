//! The sync folder on disk: its registration ([`root`]), the names the daemon uses for itself
//! in it and the lock on its directories' modes ([`disk`]), and which names are no user's file
//! ([`reserved_name`]).

pub(crate) mod disk;
pub(crate) mod reserved_name;
pub(crate) mod root;
