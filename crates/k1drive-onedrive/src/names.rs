//! The names OneDrive refuses, found before a request is spent on them.
//!
//! A refused name is blocked and listed for the person to rename, as Windows does; nothing
//! is substituted. The service decides in the end — whatever this misses is refused with
//! `400` and blocked with the service's message — so the check stays conservative: it
//! blocks only what Microsoft's page names, never a guess.
//!
//! **State owned:** none: pure functions.
//!
//! **Tested without the rest:**
// test: names_onedrive_refuses_are_found_and_others_pass
// test: a_library_refuses_forms_in_its_root_alone

use std::ffi::OsStr;

use k1drive_cloud::NameRefusal;

/// The characters no OneDrive name holds.
const FORBIDDEN: &[char] = &['"', '*', ':', '<', '>', '?', '\\', '|'];

/// Whether OneDrive refuses `name`, and why.
pub fn refuse_name(name: &OsStr) -> Option<NameRefusal> {
    let Some(name) = name.to_str() else {
        return Some(NameRefusal::NotUtf8);
    };
    if name.contains(FORBIDDEN) {
        return Some(NameRefusal::Characters);
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return Some(NameRefusal::Spaces);
    }
    let upper = name.to_ascii_uppercase();
    let device = |prefix: &str| upper.strip_prefix(prefix).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    if matches!(upper.as_str(), ".LOCK" | "CON" | "PRN" | "AUX" | "NUL" | "DESKTOP.INI")
        || device("COM")
        || device("LPT")
        || upper.contains("_VTI_")
        || name.starts_with("~$")
    {
        return Some(NameRefusal::Reserved);
    }
    None
}

/// Whether a SharePoint library refuses `name`, and why: what OneDrive refuses, and in its root
/// `forms`, the folder of the library's own pages.
pub fn refuse_name_in_library(name: &OsStr, is_in_root: bool) -> Option<NameRefusal> {
    refuse_name(name).or_else(|| (is_in_root && name.eq_ignore_ascii_case("forms")).then_some(NameRefusal::Reserved))
}

#[cfg(test)]
mod tests;
