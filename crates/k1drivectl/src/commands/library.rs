//! `library`: finding the SharePoint document libraries a person reaches, and adding one (#70). Each
//! begins with a sign-in of its own (`Accounts.SignInForLibrary`), which needs no browser where the
//! account chosen may look for libraries already, and gives it up at its end.

use anyhow::{anyhow, bail};
use k1drive_dbus::rows::SharePointSite;
use k1drive_dbus::Refusal;
use k1drive_text::{CloudService, DriveKind};
use k1drivectl::choice::command_prefix;
use k1drivectl::text::accounts::device_code_text;
use k1drivectl::text::formats::shell_word;
use k1drivectl::text::library::{library_added_text, library_find_text, library_sign_in_ended, SiteRow};
use k1drivectl::text::refusals::{explain_library_error, explain_sync_error, Context, SyncAction};
use zbus::OwnedObjectPath;

use super::add::{sign_in_page_text, SignInWatch};
use super::browser::device_code_wait;
use super::login::SIGN_IN_WAIT;
use super::sync::explain::absolute_str;
use crate::cli::{LibraryCmd, LibrarySignIn};
use crate::daemon::{variable_set, Daemon};

/// How many sites `library find` lists the libraries of, each of which is asked of SharePoint.
const SITES_SHOWN: usize = 20;

/// Whose libraries a command is about, and how a command about the same ones starts and ends.
struct Person {
    /// `/`: whoever signs in.
    account: OwnedObjectPath,
    prefix: String,
    options: String,
}

pub(crate) async fn library(daemon: &Daemon, option: Option<&str>, command: LibraryCmd) -> anyhow::Result<()> {
    match command {
        LibraryCmd::Find { text, sign_in } => {
            let person = choose_person(daemon, option, &sign_in).await?;
            let number = begin(daemon, &person, &sign_in, "read-only").await?;
            let done = find(daemon, number, &person, text.as_deref()).await;
            // The sign-in is of no use any more.
            let _ = daemon.manager.cancel_sign_in(number).await;
            done
        }
        LibraryCmd::Add { address, folder, mode, sign_in } => {
            let folder = absolute_str(&folder)?;
            let person = choose_person(daemon, option, &sign_in).await?;
            let number = begin(daemon, &person, &sign_in, &mode).await?;
            let done = add(daemon, number, &person, &address, &folder, &mode).await;
            if done.is_err() {
                let _ = daemon.manager.cancel_sign_in(number).await;
            }
            done
        }
    }
}

/// The account chosen; whoever signs in where the command says so, or there is no account.
async fn choose_person(daemon: &Daemon, option: Option<&str>, asked: &LibrarySignIn) -> anyhow::Result<Person> {
    let accounts = daemon.accounts().await?;
    daemon.check_loaded(&accounts).await?;
    if !asked.is_of_another() && !(accounts.is_empty() && option.is_none()) {
        let chosen = daemon.chosen(option).await?;
        return Ok(Person { account: chosen.account.path.clone(), prefix: chosen.prefix(), options: String::new() });
    }
    let options = match (&asked.client_id, &asked.tenant) {
        (Some(client_id), Some(tenant)) => format!(" --client-id {} --tenant {}", shell_word(client_id), shell_word(tenant)),
        (Some(client_id), None) => format!(" --client-id {}", shell_word(client_id)),
        (None, _) if asked.another_account => " --another-account".to_owned(),
        (None, _) => String::new(),
    };
    Ok(Person { account: OwnedObjectPath::try_from("/")?, prefix: "k1drivectl".to_owned(), options })
}

/// Signs in to look for libraries that are to be synced in `mode`: the sign-in's number, once it
/// went through.
async fn begin(daemon: &Daemon, person: &Person, asked: &LibrarySignIn, mode: &str) -> anyhow::Result<u32> {
    let watch = SignInWatch::start(daemon).await?;
    let (client_id, tenant) = (asked.client_id.as_deref().unwrap_or_default(), asked.tenant.as_deref().unwrap_or_default());
    let is_account = person.account.as_str() != "/";
    let explain = |error: zbus::Error| {
        let why = explain_library_error("cannot look for SharePoint libraries", &error);
        anyhow!(if is_account { format!("{why}. --another-account signs in with one that is not here") } else { why })
    };
    let (number, wait) = if asked.device_code {
        let begun = daemon.manager.sign_in_for_library_with_device_code(&person.account, client_id, tenant, mode).await;
        let (number, code, address, expires_in) = begun.map_err(explain)?;
        if code.is_empty() {
            return Ok(number);
        }
        print!("{}", device_code_text("To find your organization's SharePoint libraries", &code, &address, expires_in));
        (number, device_code_wait(expires_in))
    } else {
        let (number, url) = daemon.manager.sign_in_for_library(&person.account, client_id, tenant, mode).await.map_err(explain)?;
        if url.is_empty() {
            return Ok(number);
        }
        print!("{}", sign_in_page_text(&url, CloudService::OneDrive.company(), "to find your organization's SharePoint libraries"));
        (number, SIGN_IN_WAIT)
    };
    let (outcome, message) = watch.wait(daemon, number, wait).await?;
    match library_sign_in_ended(&outcome, &message) {
        Ok(()) => Ok(number),
        Err(why) => bail!("{why}"),
    }
}

/// `library add`: the library `address` is in, with the folder `folder`, signed in with the sign-in
/// `number`, which was for `mode`.
async fn add(daemon: &Daemon, number: u32, person: &Person, address: &str, folder: &str, mode: &str) -> anyhow::Result<()> {
    // Without the answer limit: answered once the folder is registered.
    let added = daemon.unlimited_manager().await?.add_library(number, address, folder).await;
    let path = added.map_err(|error| match Refusal::from_error(&error) {
        // The folder's own refusals, said as `sync register` says them.
        Some(refusal) if !matches!(refusal, Refusal::InvalidArgs | Refusal::BusFailed) => {
            let context = Context { prefix: &person.prefix, drive: DriveKind::SharePoint, ..Default::default() };
            anyhow!("the library was not added: {}", explain_sync_error(SyncAction::Register(folder), &error, context))
        }
        _ => anyhow!(explain_library_error("the library was not added", &error)),
    })?;
    let account = daemon.account(&path).await?;
    let label = account.label().await?;
    // Not `Mode` beside it: SharePoint's answer may come between the two reads, and the library would
    // be read-only for no reason.
    let library_read_only = crate::read::library_read_only(&account).await?;
    let several = daemon.accounts().await?.len() > 1;
    print!("{}", library_added_text(&label, folder, mode == "read-write", &library_read_only, &command_prefix(Some(&label), several, variable_set())));
    Ok(())
}

/// `library find`: the sites `text` finds, or without it those the person follows, each with its
/// libraries.
async fn find(daemon: &Daemon, number: u32, person: &Person, text: Option<&str>) -> anyhow::Result<()> {
    let found = match text {
        Some(text) => daemon.manager.search_sites(number, text).await,
        None => daemon.manager.followed_sites(number).await,
    };
    let (sites, is_cut) = found.map_err(|error| anyhow!(explain_library_error("the sites cannot be listed", &error)))?;
    let is_cut = is_cut || sites.len() > SITES_SHOWN;
    let mut rows = Vec::new();
    for SharePointSite { id, name, web_url } in sites.into_iter().take(SITES_SHOWN) {
        let found = daemon.manager.site_libraries(number, &id).await;
        let found = found.map(|(entries, _)| entries.into_iter().map(|library| (library.name, library.web_url)).collect());
        rows.push(SiteRow { name, web_url, libraries: found.map_err(|error| error.to_string()) });
    }
    print!("{}", library_find_text(&rows, is_cut, text, &person.prefix, &person.options));
    Ok(())
}
