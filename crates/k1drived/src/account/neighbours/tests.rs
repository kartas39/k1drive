use super::*;
use crate::config::Paths;
use k1drive_cloud::reachability::RequestEnd;
use k1drive_cloud::transfer_pool::Class;
use k1drive_oauth::secret::RefreshTokenMemoryStore;
use k1drive_proxy::http_client::HttpClient;

/// The second drive of a sign-in is made on the slots, the throttle and the reachability of the
/// first, with a pause of its own; another person's has its own of all.
#[test]
fn the_drives_of_one_sign_in_share_a_transfer_pool() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let config = Arc::new(ConfigStore::open(&paths));
    let siblings = Arc::new(Siblings::default());
    let account = |person: &str| {
        let id = config.add_account(&format!("{person} {}", config.snapshot().accounts.len())).unwrap().id;
        config.record_person(&id, person).unwrap();
        let beside = siblings.find_connection_beside(&config.snapshot(), &id);
        let (paths, secrets) = (paths.account(&id).unwrap(), Arc::new(RefreshTokenMemoryStore::default()));
        let service = AccountService::new(Arc::clone(&config), &id, paths, ServiceEndpoints::real(), secrets, Duration::from_secs(1), &HttpClient::direct(), beside.as_ref());
        siblings.add(&service);
        service
    };
    let (first, second, stranger) = (account("P1"), account("P1"), account("P2"));
    second.connection().pool().set_paused(true);
    assert!(first.connection().pool().try_acquire(Class::Upload).is_some(), "the pause of one drive is its own");
    first.connection().pool().throttled(None);
    first.connection().reachability().note(RequestEnd::Unanswered { began: std::time::Instant::now() });
    let said = |account: &AccountService| (account.connection().pool().throughput().retry_after > 0, account.connection().reachability().is_unreachable());
    assert_eq!((said(&second), said(&stranger)), ((true, true), (false, false)));
}
