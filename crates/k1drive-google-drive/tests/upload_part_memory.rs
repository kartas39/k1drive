//! What one part of an upload holds while it is sent to Google Drive: at most four reads
//! (`docs/design/writes.md` §4.3). This binary counts every byte it holds; a part of 10 MiB goes
//! through `CloudDrive::send_upload_part` to a server on the loopback that takes the body in
//! 64 KiB reads and drops it, and answers as a resumable session does.

use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use k1drive_cloud::counting_allocator::CountingAllocator;
use k1drive_cloud::upload_sink::UploadSink;
use k1drive_cloud::{CloudDrive, CloudItemId, ContentNotRead, UploadContent, UploadPart, UploadPartAnswer, UploadSession, UploadTarget};
use k1drive_google_drive::drive_api::DriveApiClient;
use k1drive_google_drive::GoogleDrive;
use k1drive_oauth::token::StaticToken;
use k1drive_proxy::http_client::HttpClient;
use url::Url;

#[global_allocator]
static HELD: CountingAllocator = CountingAllocator::new();

/// The size of a part: Google's, a multiple of 256 KiB.
const PART: u64 = 10 * 1024 * 1024;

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
    let (first_size, size) = (256 * 1024, 4 * PART);
    let sink = UploadSink::start(format!("HTTP/1.1 308 Resume Incomplete\r\nrange: bytes=0-{}\r\ncontent-length: 0\r\n\r\n", first_size + PART - 1)).await;
    let base = Url::parse(&format!("{}/", sink.address())).unwrap();
    let drive = GoogleDrive::new(DriveApiClient::new(base, Arc::new(StaticToken::new("T")), &HttpClient::direct()));
    let session = UploadSession { address: format!("{}/upload/session", sink.address()), expires_at: None, size };
    let target = UploadTarget::NewFile { parent: CloudItemId::new("R"), name: "a.bin".into(), requested_id: None };
    let content: Arc<dyn UploadContent> = Arc::new(ReadAnew);
    // A first part makes the client, its connection and the runtime's own.
    let first = UploadPart::new(Arc::clone(&content), 0, first_size).unwrap();
    drive.send_upload_part(&target, &session, &first).await.expect("the first part");

    let before = HELD.begin_peak();
    let part = UploadPart::new(content, first_size, PART).unwrap();
    let answer = drive.send_upload_part(&target, &session, &part).await.expect("the part");
    let held = HELD.peak() - before;

    assert!(matches!(answer, UploadPartAnswer::More(_)), "{answer:?}");
    assert_eq!(sink.received(), first_size + PART, "every byte of both parts went");
    assert!(held < 4 * UploadPart::READ, "a part of {PART} bytes held {held} bytes at once");
}
