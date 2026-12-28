use super::*;

#[test]
fn each_reason_is_read_back_from_its_word() {
    for reason in LibraryReadOnly::ALL {
        assert_eq!(LibraryReadOnly::from_word(reason.as_str()), Some(reason));
    }
    assert_eq!(LibraryReadOnly::from_word(""), None);
}
