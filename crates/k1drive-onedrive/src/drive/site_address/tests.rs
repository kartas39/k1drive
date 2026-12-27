use super::*;

#[test]
fn a_sharepoint_address_without_its_own_authorisation_needs_a_token_of_its_host() {
    let cases = [
        ("https://contoso.sharepoint.com/sites/a/_api/v2.0/drives/D/items/I/uploadSession?guid='1'&dc=0", Some("contoso.sharepoint.com")),
        ("https://Contoso-My.SharePoint.com/personal/a/_layouts/15/download.aspx?UniqueId=1", Some("contoso-my.sharepoint.com")),
        ("https://contoso.sharepoint.com/download.aspx?UniqueId=1&tempauth=v1.ey", None),
        ("https://contoso.sharepoint.com/download.aspx?TempAuth=v1.ey", None),
        ("http://contoso.sharepoint.com/download.aspx?UniqueId=1", None),
        ("https://contoso.sharepoint.com.example/download.aspx", None),
        ("https://evilsharepoint.com/download.aspx", None),
        ("https://sharepoint.com/download.aspx", None),
        ("https://my.microsoftpersonalcontent.com/personal/a/download.aspx?UniqueId=1", None),
        ("https://example.com/?host=contoso.sharepoint.com", None),
    ];
    for (address, expected) in cases {
        assert_eq!(find_site_to_authorise(&Url::parse(address).unwrap()).as_deref(), expected, "{address}");
    }
}
