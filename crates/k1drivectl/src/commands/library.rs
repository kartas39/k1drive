//! `library`: finding the SharePoint document libraries one account reaches, and adding one (#70), through
//! `io.github.kartas39.K1Drive.Libraries`.

use anyhow::{anyhow, bail};
use k1drive_dbus::accounts::{AccountProxy, LibrariesProxy};
use k1drive_dbus::rows::SharePointSite;
use k1drive_dbus::Refusal;
use k1drivectl::choice::command_prefix;
use k1drivectl::text::library::{consent_first_text, library_added_text, library_find_text, SiteRow};
use k1drivectl::text::refusals::{explain_library_error, explain_sync_error, Context, SyncAction};

use super::sync::explain::absolute_str;
use crate::cli::LibraryCmd;
use crate::daemon::{variable_set, Chosen, Daemon};

/// How many sites `library find` lists the libraries of, each of which is asked of SharePoint.
const SITES_SHOWN: usize = 20;

pub(crate) async fn library(daemon: &Daemon, option: Option<&str>, command: LibraryCmd) -> anyhow::Result<()> {
    let chosen = daemon.chosen(option).await?;
    let libraries = daemon.libraries(&chosen.account.path).await?;
    match command {
        LibraryCmd::Find { text } => find(daemon, &chosen, &libraries, text.as_deref()).await,
        LibraryCmd::Add { address, folder } => {
            let folder = absolute_str(&folder)?;
            require_consent(daemon, &chosen).await?;
            // Without the answer limit: answered once the folder is registered.
            let added = daemon.unlimited_libraries(&chosen.account.path).await?.add(&address, &folder).await;
            let path = added.map_err(|error| match Refusal::from_error(&error) {
                // The folder's own refusals, said as `sync register` says them.
                Some(refusal) if !matches!(refusal, Refusal::InvalidArgs | Refusal::BusFailed) => {
                    let context = Context { prefix: &chosen.prefix(), service: chosen.account.service, ..Default::default() };
                    anyhow!("the library was not added: {}", explain_sync_error(SyncAction::Register(&folder), &error, context))
                }
                _ => anyhow!(explain_library_error("the library was not added", &error)),
            })?;
            let account = daemon.account(&path).await?;
            let (label, is_read_write) = (account.label().await?, account.mode().await? == "read-write");
            // There are several accounts now: the library's and the one it was added with.
            print!("{}", library_added_text(&label, &folder, is_read_write, &command_prefix(Some(&label), true, variable_set())));
            Ok(())
        }
    }
}

/// `library find`: the sites `text` finds, or without it those the person follows, each with its
/// libraries.
async fn find(daemon: &Daemon, chosen: &Chosen, libraries: &LibrariesProxy<'_>, text: Option<&str>) -> anyhow::Result<()> {
    require_consent(daemon, chosen).await?;
    let found = match text {
        Some(text) => libraries.search_sites(text).await,
        None => libraries.followed_sites().await,
    };
    let (sites, is_cut) = found.map_err(|error| anyhow!(explain_library_error("the sites cannot be listed", &error)))?;
    let is_cut = is_cut || sites.len() > SITES_SHOWN;
    let mut rows = Vec::new();
    for SharePointSite { id, name, web_url } in sites.into_iter().take(SITES_SHOWN) {
        let found = libraries.site_libraries(&id).await;
        let found = found.map(|(entries, _)| entries.into_iter().map(|library| (library.name, library.web_url)).collect());
        rows.push(SiteRow { name, web_url, libraries: found.map_err(|error| error.to_string()) });
    }
    print!("{}", library_find_text(&rows, is_cut, text, &chosen.prefix()));
    Ok(())
}

/// Refuses before SharePoint is asked when the account has not given the consent to find its
/// organization's libraries: `account consent --libraries` asks for it. While the kind of the
/// account is not known, whether it has any is not known either: the daemon answers.
async fn require_consent(daemon: &Daemon, chosen: &Chosen) -> anyhow::Result<()> {
    let account: AccountProxy<'_> = daemon.account(&chosen.account.path).await?;
    if account.libraries_consent().await? == "not-given" {
        bail!("{}", consent_first_text(&chosen.account.label, &chosen.prefix()));
    }
    Ok(())
}
