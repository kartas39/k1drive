use std::os::unix::ffi::OsStrExt;

use super::*;

#[test]
fn names_onedrive_refuses_are_found_and_others_pass() {
    let cases = [
        ("a:b.txt", Some(NameRefusal::Characters)),
        ("what?", Some(NameRefusal::Characters)),
        ("pipe|.txt", Some(NameRefusal::Characters)),
        (" lead", Some(NameRefusal::Spaces)),
        ("trail ", Some(NameRefusal::Spaces)),
        ("CON", Some(NameRefusal::Reserved)),
        ("com7", Some(NameRefusal::Reserved)),
        ("LPT0", Some(NameRefusal::Reserved)),
        ("Desktop.ini", Some(NameRefusal::Reserved)),
        (".lock", Some(NameRefusal::Reserved)),
        ("my_vti_file", Some(NameRefusal::Reserved)),
        ("~$doc.docx", Some(NameRefusal::Reserved)),
        ("CON.txt", None),
        ("COM10", None),
        ("console", None),
        ("Отчёт 2024.docx", None),
        ("a b", None),
        (".hidden", None),
    ];
    for (name, expected) in cases {
        assert_eq!(refuse_name(OsStr::new(name)), expected, "{name:?}");
    }
    assert_eq!(refuse_name(OsStr::from_bytes(b"caf\xe9")), Some(NameRefusal::NotUtf8));
}

#[test]
fn a_library_refuses_forms_in_its_root_alone() {
    let refuse = |name: &str, is_in_root| refuse_name_in_library(OsStr::new(name), is_in_root);
    assert_eq!(refuse("forms", true), Some(NameRefusal::Reserved));
    assert_eq!(refuse("Forms", true), Some(NameRefusal::Reserved));
    assert_eq!(refuse("forms", false), None);
    assert_eq!(refuse("forms.txt", true), None);
    assert_eq!(refuse("CON", false), Some(NameRefusal::Reserved));
    assert_eq!(refuse_name(OsStr::new("forms")), None, "OneDrive takes it");
}
