use super::*;

struct Folder {
    unsent: u64,
    is_request_in_flight: bool,
    is_coming_up: bool,
}

#[async_trait]
impl AccountFolder for Folder {
    async fn count_unsent_to_send(&self) -> u64 {
        self.unsent
    }

    async fn is_coming_up(&self) -> bool {
        self.is_coming_up
    }

    fn has_request_in_flight(&self) -> bool {
        self.is_request_in_flight
    }

    fn quota_read(&self, _quota: &k1drive_cloud::Quota) {}

    async fn hold_unsent_changes(&self) -> HeldUnsentChanges {
        HeldUnsentChanges { unsent: self.unsent, is_request_in_flight: self.is_request_in_flight }
    }
}

#[tokio::test]
async fn an_account_waits_for_every_folder_it_has() {
    let folder = |unsent, is_request_in_flight, is_coming_up| Arc::new(Folder { unsent, is_request_in_flight, is_coming_up });
    let quiet = [folder(0, false, false), folder(0, false, false)];
    assert_eq!((count_unsent(&quiet).await, is_any_coming_up(&quiet).await), (0, false));
    assert_eq!(hold_all(&quiet).await, HeldUnsentChanges { unsent: 0, is_request_in_flight: false });

    let busy = [folder(2, false, false), folder(3, true, false), folder(0, false, true)];
    assert_eq!((count_unsent(&busy).await, is_any_coming_up(&busy).await), (5, true));
    assert_eq!(hold_all(&busy).await, HeldUnsentChanges { unsent: 5, is_request_in_flight: true });
}
