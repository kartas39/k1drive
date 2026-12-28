use super::*;
use crate::config::Paths;
use k1drive_oauth::secret::RefreshTokenMemoryStore;
use k1drive_proxy::http_client::HttpClient;

/// The second drive of a sign-in is made on the transfer pool and the reachability of the first;
/// another person's has its own.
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
    assert!(Arc::ptr_eq(first.connection().pool(), second.connection().pool()));
    assert!(Arc::ptr_eq(first.connection().reachability(), second.connection().reachability()));
    assert!(!Arc::ptr_eq(first.connection().pool(), stranger.connection().pool()));
}
