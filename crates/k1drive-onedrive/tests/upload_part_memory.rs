//! What one part of an upload holds while it is sent to OneDrive: at most four reads
//! (`docs/design/writes.md` §4.3). This binary counts every byte it holds; a part of 10 MiB goes
//! through `CloudDrive::send_upload_part` to a server on the loopback that takes the body in
//! 64 KiB reads and drops it, and answers as an upload session does.

use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use k1drive_cloud::counting_allocator::CountingAllocator;
use k1drive_cloud::upload_sink::UploadSink;
use k1drive_cloud::{CloudDrive, CloudItemId, ContentNotRead, UploadContent, UploadPart, UploadPartAnswer, UploadSession, UploadTarget};
use k1drive_oauth::token::StaticToken;
use k1drive_onedrive::drive::{DriveClient, FRAGMENT_SIZE, FRAGMENT_UNIT};
use k1drive_onedrive::OneDrive;
use k1drive_proxy::http_client::HttpClient;
use url::Url;

#[global_allocator]
static HELD: CountingAllocator = CountingAllocator::new();

/// A content each read of which is made anew, as a read of a file is.
struct ReadAnew;

#[async_trait]
impl UploadContent for ReadAnew {
    async fn read(&self, offset: u64, len: usize) -> Result<Bytes, ContentNotRead> {
        Ok(Bytes::from(vec![(offset % 251) as u8; len]))
    }
}

#[tokio::test(flavor = "current_thread")]
async fn an_upload_part_holds_at_most_four_reads() {
    let size = 4 * FRAGMENT_SIZE;
    let body = format!("{{\"nextExpectedRanges\":[\"{FRAGMENT_SIZE}-\"]}}");
    let sink = UploadSink::start(format!("HTTP/1.1 202 Accepted\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}", body.len())).await;
    let base = Url::parse(&format!("{}/", sink.address())).unwrap();
    let drive = OneDrive::new(DriveClient::new(base, Arc::new(StaticToken::new("T")), &HttpClient::direct()));
    let session = UploadSession { address: format!("{}/up/s1", sink.address()), expires_at: None, size };
    let target = UploadTarget::NewFile { parent: CloudItemId::new("R"), name: "a.bin".into(), requested_id: None };
    let content: Arc<dyn UploadContent> = Arc::new(ReadAnew);
    // A first part makes the client, its connection and the runtime's own.
    let first = UploadPart::new(Arc::clone(&content), 0, FRAGMENT_UNIT).unwrap();
    drive.send_upload_part(&target, &session, &first).await.expect("the first part");

    let before = HELD.begin_peak();
    let part = UploadPart::new(content, FRAGMENT_UNIT, FRAGMENT_SIZE).unwrap();
    let answer = drive.send_upload_part(&target, &session, &part).await.expect("the part");
    let held = HELD.peak() - before;

    assert!(matches!(answer, UploadPartAnswer::More(_)), "{answer:?}");
    assert_eq!(sink.received(), FRAGMENT_UNIT + FRAGMENT_SIZE, "every byte of both parts went");
    assert!(held < 4 * UploadPart::READ, "a part of {FRAGMENT_SIZE} bytes held {held} bytes at once");
}
