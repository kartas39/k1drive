use super::*;

#[test]
fn every_kind_is_read_back_from_its_word() {
    for kind in DriveKind::ALL {
        assert_eq!(DriveKind::from_word(kind.as_str()), Some(kind));
    }
    assert_eq!(DriveKind::from_word("dropbox"), None);
}

#[test]
fn a_library_is_sharepoint_whose_service_is_onedrive() {
    assert_eq!(DriveKind::of(CloudService::OneDrive, true), DriveKind::SharePoint);
    assert_eq!((DriveKind::SharePoint.name(), DriveKind::SharePoint.company()), ("SharePoint", "Microsoft"));
    for service in CloudService::ALL {
        assert_eq!(DriveKind::from(service).service(), service);
    }
    assert_eq!(DriveKind::of(CloudService::GoogleDrive, true), DriveKind::GoogleDrive, "Google Drive has no libraries");
}
