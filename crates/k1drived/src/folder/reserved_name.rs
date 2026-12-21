//! The names in the folder that are no user's file.

/// Whether a name is one k1drive keeps for itself (a new folder's `.k1drive-new-<id>`, an
/// entry set aside, ...), never a user's file.
pub(crate) fn reserved(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().starts_with(k1drive_fs::directory_entry_name::RESERVED_PREFIX.as_bytes())
}
