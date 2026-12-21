//! The name the folder shows an item of the cloud under, made from the name the cloud has it
//! under ([`Item::cloud_own_name`](crate::Item::cloud_own_name)): the one rule of it.
//!
//! **State owned:** none. The shown name is the row's cloud name (`items.cloud_name`), written by
//! the writers of a cloud name alone, each through this rule.
//!
//! **Answers for:** the own name with a web link's extension, shortened where Linux would not
//! take it ([`shorten_name`]), with the duplicate number the item is shown under
//! ([`show_with_number`]). Nothing works an own name out of a shown one: the shortening and the
//! number cannot be taken back.
//!
//! **Tested without the rest:**
// test: a_name_linux_takes_is_shown_as_it_is
// test: a_longer_name_keeps_its_beginning_and_its_end
// test: a_shortened_name_is_whole_letters_of_any_script
// test: names_that_differ_at_their_end_stay_apart
// test: a_web_links_extension_stays_whole_at_the_end
// test: a_number_after_a_shortened_name_cuts_nothing_of_it

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};

use k1drive_fs::directory_entry_name::NAME_MAX;

use crate::duplicate_number::show_with_number;

/// How many bytes of its beginning a shortened name keeps, in whole letters: 78 Cyrillic ones.
///
/// The rule of [`shorten_name`] is the same on every computer, and is not to be changed
/// lightly: under another rule the folder shows the same items under other names, which renames
/// the files in people's folders.
pub(crate) const KEPT_BEGINNING: usize = 157;

/// How many bytes of its end a shortened name keeps, in whole letters: 40 Cyrillic ones, the
/// extension among them. Long names often differ at their end alone ("часть 1", "часть 2", a date,
/// a version): cut at the end, such names would come out the same and be told apart by numbers
/// alone, given in the order the cloud listed them, so that `(2)` could be the third part.
pub(crate) const KEPT_END: usize = 80;

/// What stands where a name was shortened: one letter, three bytes.
const SHORTENED_MARK: &str = "…";

/// The most bytes a shortened name has: 240. Programs save through a file beside the one they
/// save, under a longer name: Qt's `QSaveFile`, which KDE programs use, saves over a name of 248
/// bytes and fails from 249 on (Qt 6.12.1). A number after a shortened name stays under that.
pub(crate) const SHORTENED_MAX: usize = KEPT_BEGINNING + SHORTENED_MARK.len() + KEPT_END;

/// The mark of the largest number a row can be shown under, ` (4294967295)`: 13 bytes.
const LONGEST_NUMBER_MARK: usize = " ()".len() + u32::MAX.ilog10() as usize + 1;

// A number always has room after a shortened name: `add_mark` makes room by cutting what stands
// before the extension, which is where "часть 2" is.
const _: () = assert!(SHORTENED_MAX + LONGEST_NUMBER_MARK <= NAME_MAX);

/// The name the folder shows an item under that the cloud has under `own_name`: with the web
/// link extension `web_link_extension`, shortened when that is longer than Linux takes
/// ([`shorten_name`]), and then under `number` when there is one ([`show_with_number`]). Pure.
pub fn make_shown_name(own_name: &str, web_link_extension: Option<&str>, number: Option<u32>) -> OsString {
    let whole = format!("{own_name}{}", web_link_extension.unwrap_or_default());
    let shown = shorten_name(&whole);
    match number {
        Some(number) => show_with_number(OsStr::new(shown.as_ref()), web_link_extension, number),
        None => OsString::from(shown.into_owned()),
    }
}

/// `name` as the folder can show it: as it is when it has at most [`NAME_MAX`] bytes; otherwise
/// as many whole letters of its beginning as fit in [`KEPT_BEGINNING`] bytes, `…`, and as many
/// whole letters of its end as fit in [`KEPT_END`]. The end is taken with the extension in it, so
/// the rule needs to know nothing of extensions, nor of a dot in the middle of a sentence. A
/// letter is a `char`: a letter made of two, or an emoji, may be cut in two, and the name is
/// valid text all the same. Pure.
pub(crate) fn shorten_name(name: &str) -> Cow<'_, str> {
    if name.len() <= NAME_MAX {
        return Cow::Borrowed(name);
    }
    let mut beginning = KEPT_BEGINNING;
    while !name.is_char_boundary(beginning) {
        beginning -= 1;
    }
    let mut end = name.len() - KEPT_END;
    while !name.is_char_boundary(end) {
        end += 1;
    }
    Cow::Owned(format!("{}{SHORTENED_MARK}{}", &name[..beginning], &name[end..]))
}

#[cfg(test)]
mod tests;
