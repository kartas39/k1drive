use std::io;
use std::os::unix::fs::FileExt;
use std::sync::Mutex;
use std::time::Duration;

use bytes::Bytes;
use k1drive_cloud::transfer_pool::TransferPool;
use k1drive_onedrive::quickxor::QuickXor;

use super::guards::Tuning;
use super::target::Target;
use super::*;

/// What one read of the network brings.
const NETWORK_READ: usize = 10_000;

/// A source whose streams bring [`NETWORK_READ`] bytes at a time, and whose first stream
/// ends after `cut_at` bytes of the content: with an error, or as if it were whole.
struct CutSource {
    content: Vec<u8>,
    cut_at: usize,
    with_error: bool,
    /// Where each fetch began.
    asked_from: Mutex<Vec<u64>>,
}

impl CutSource {
    fn new(with_error: bool) -> Self {
        // More than a buffer before the cut, and the cut inside the second one.
        let content = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        Self { content, cut_at: 300_123, with_error, asked_from: Mutex::default() }
    }

    fn size(&self) -> u64 {
        self.content.len() as u64
    }

    fn asked_from(&self) -> Vec<u64> {
        self.asked_from.lock().unwrap().clone()
    }
}

#[async_trait]
impl ContentSource for CutSource {
    async fn fetch(&self, _item: &CloudItemReference, from: u64, end: Option<u64>) -> Result<Fetched, SourceError> {
        let mut asked_from = self.asked_from.lock().unwrap();
        let is_cut = asked_from.is_empty();
        asked_from.push(from);
        let end = if is_cut { self.cut_at } else { end.map_or(self.content.len(), |end| self.content.len().min(end as usize)) };
        let mut reads: Vec<io::Result<Bytes>> = self.content[from as usize..end].chunks(NETWORK_READ).map(|read| Ok(Bytes::copy_from_slice(read))).collect();
        if is_cut && self.with_error {
            reads.push(Err(io::Error::other("the connection is gone")));
        }
        let mut hasher = QuickXor::new();
        hasher.update(&self.content);
        Ok(Fetched {
            served_from: from,
            size: Some(self.size()),
            mtime: SystemTime::UNIX_EPOCH,
            version: Some(Version { content_tag: "c1".to_string().into(), hash: Some(ContentHash::new(hasher.finish_base64())) }),
            stream: Box::new(tokio_util::io::StreamReader::new(futures_util::stream::iter(reads))),
        })
    }

    fn content_hasher(&self) -> Box<dyn ContentHasher> {
        Box::new(QuickXor::new())
    }

    fn content_hasher_at(&self, offset: u64) -> Option<Box<dyn ContentHasher>> {
        Some(Box::new(QuickXor::at(offset)))
    }
}

/// What came before a stream broke or ended early is on disk, though it filled no buffer: the
/// next fetch asks from its end, and the file is whole. In one stream and in parts.
#[tokio::test]
async fn a_download_goes_on_from_the_last_byte_that_came_before_its_stream_was_cut() {
    let tuning = Tuning { checkpoint_every: None, back_off: Duration::ZERO };
    let split = Split::new(TransferPool::new(4), Share::new());
    let item = item_of_test_drive("id");
    for in_parts in [false, true] {
        for with_error in [true, false] {
            let source = CutSource::new(with_error);
            let file = tempfile::tempfile().unwrap();
            let target = Target::new(file.try_clone().unwrap());
            let downloaded = match in_parts {
                true => parts::download(&target, &item, source.size(), &source, None, &split, &tuning).await,
                false => download::download(&target, &item, source.size(), &source, None, &tuning).await,
            };
            let case = format!("in parts: {in_parts}, cut with an error: {with_error}");
            assert_eq!(downloaded.map(|downloaded| downloaded.size), Ok(source.size()), "{case}");
            assert_eq!(source.asked_from(), [0, source.cut_at as u64], "{case}");
            let mut on_disk = vec![0; source.content.len()];
            file.read_exact_at(&mut on_disk, 0).unwrap();
            assert!(on_disk == source.content && file.metadata().unwrap().len() == source.size(), "{case}: the file is not the content");
        }
    }
}
