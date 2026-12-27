use std::sync::Arc;
use std::time::{Duration, Instant};

use k1drive_oauth::secret::RefreshTokenMemoryStore;

use crate::account::state::{AccountSnapshot, SignInState, WritesRefusal};
use crate::account::testing::single_account;
use crate::account::AccountService;
use crate::cloud_service::ServiceEndpoints;
use crate::config::{ConfigError, DriveId, Mode};

const READ_WRITE: &str = "Files.ReadWrite User.Read offline_access";
const READ: &str = "Files.Read User.Read offline_access";

/// What the account says while `fact` is taken in and `account.json` cannot be written yet: the
/// first state that has the fact in it, by `is_seen`. The account was read-write, on drive D1.
async fn state_before_the_cache_is_written(fact: fn(&AccountService), is_seen: fn(&AccountSnapshot) -> bool) -> AccountSnapshot {
    let dir = tempfile::tempdir().unwrap();
    // Asked nothing: no sign-in is made.
    let nowhere = ServiceEndpoints::at(&"http://127.0.0.1:1/".parse().unwrap());
    let account = single_account(dir.path(), nowhere, Arc::new(RefreshTokenMemoryStore::default()), Duration::from_secs(5)).await.unwrap();
    account.config().record_drive(account.id(), &DriveId::new("D1").unwrap()).unwrap();
    let read_write = account.config().update_account(account.id(), |a| {
        a.mode = Mode::ReadWrite;
        Ok::<_, ConfigError>(())
    });
    read_write.unwrap();
    account.state().update(|s| s.state = SignInState::SignedIn);
    account.take_token_facts(&account.read_grant(READ_WRITE, READ_WRITE).with_drive("D1"));
    let before = account.state().get();
    assert_eq!((before.mode, before.writes_refusal), (Mode::ReadWrite, None), "the account runs read-write");

    let cache = crate::panic::lock(&account.cache_lock);
    std::thread::scope(|threads| {
        threads.spawn(|| fact(&account));
        let deadline = Instant::now() + Duration::from_secs(20);
        let seen = loop {
            let now = account.state().get();
            if is_seen(&now) || Instant::now() > deadline {
                break now;
            }
            std::thread::yield_now();
        };
        // Let go of before anything is asserted: the thread waits for it.
        drop(cache);
        assert!(is_seen(&seen), "the fact was not published while the cache was held");
        seen
    })
}

/// Another drive is published with the refusal it means, and before the disk is waited for: while
/// it is, the folder, which holds its sending by the refusal, does not read the new drive with
/// leave to write.
#[tokio::test]
async fn another_drive_is_not_said_with_leave_to_write_while_the_disk_is_waited_for() {
    let seen = state_before_the_cache_is_written(|account| account.drive_seen("D9"), |s| s.live_drive == "D9").await;
    assert!(matches!(seen.writes_refusal, Some(WritesRefusal::DriveMismatch { .. })), "{:?}", seen.writes_refusal);
    assert_eq!(seen.mode, Mode::ReadOnly);
}

/// So is a grant that cannot write any more.
#[tokio::test]
async fn a_narrower_grant_is_not_said_with_leave_to_write_while_the_disk_is_waited_for() {
    let seen = state_before_the_cache_is_written(|account| account.note_granted(READ_WRITE, READ), |s| s.granted_scopes == READ).await;
    assert_eq!((seen.writes_refusal, seen.mode), (Some(WritesRefusal::SignInToWrite), Mode::ReadOnly));
}
