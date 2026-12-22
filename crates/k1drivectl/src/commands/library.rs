//! `library`: the SharePoint document libraries of one account (#70), through
//! `io.github.kartas39.K1Drive.Libraries`.

use anyhow::{anyhow, bail, Context as _};
use k1drive_dbus::accounts::{AccountProxy, LibrariesProxy};
use k1drive_dbus::rows::SharePointSite;
use k1drive_dbus::Refusal;
use k1drivectl::text::library::{choose_library, consent_first_text, remove_library_question_text, library_added_text, library_find_text, library_list_text, library_removed_text, SiteRow};
use k1drivectl::text::refusals::{explain_library_error, explain_sync_error, Context, SyncAction};
use k1drivectl::text::status::account_block;

use super::sync::explain::absolute_str;
use crate::cli::LibraryCmd;
use crate::daemon::{Chosen, Daemon};
use crate::read;

/// How many sites `library find` lists the libraries of, each of which is asked of SharePoint.
const SITES_SHOWN: usize = 20;

pub(crate) async fn library(daemon: &Daemon, option: Option<&str>, command: LibraryCmd) -> anyhow::Result<()> {
    if matches!(command, LibraryCmd::List) {
        return list(daemon, option).await;
    }
    let chosen = daemon.chosen(option).await?;
    let libraries = daemon.libraries(&chosen.account.path).await?;
    match command {
        LibraryCmd::List => Ok(()),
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
            let is_read_write = daemon.account(&chosen.account.path).await?.mode().await? == "read-write";
            print!("{}{}", chosen.tag(), library_added_text(&read::library_row(daemon, &path).await?, is_read_write, &chosen.prefix()));
            Ok(())
        }
        LibraryCmd::Remove { library, yes } => {
            let mut rows = Vec::new();
            for path in libraries.list().await? {
                rows.push((read::library_row(daemon, &path).await?, path));
            }
            let shown: Vec<_> = rows.iter().map(|(row, _)| row.clone()).collect();
            let row = choose_library(&shown, &library, &chosen.prefix()).map_err(|why| anyhow!(why))?;
            let (_, path) = rows.iter().find(|(other, _)| other.id == row.id).context("a library that was listed")?;
            super::sync::folder::ask_to_go_on(&[daemon.sync(path).await?], yes, "SharePoint", &remove_library_question_text(row)).await?;
            // Without the answer limit: answered once the folder is forgotten.
            let removed = daemon.unlimited_libraries(&chosen.account.path).await?.remove(&path.as_ref()).await;
            removed.map_err(|error| anyhow!(explain_library_error("the library was not removed", &error)))?;
            print!("{}{}", chosen.tag(), library_removed_text(row));
            Ok(())
        }
    }
}

/// `library list`: the chosen account's libraries; every account's when there are several and
/// none is chosen.
async fn list(daemon: &Daemon, option: Option<&str>) -> anyhow::Result<()> {
    let shown = daemon.shown(option).await?;
    daemon.check_loaded(&shown.accounts).await?;
    for account in &shown.accounts {
        let libraries = daemon.libraries(&account.path).await?;
        let mut rows = Vec::new();
        for path in libraries.list().await? {
            match read::library_row(daemon, &path).await {
                Ok(row) => rows.push(row),
                // Removed while this ran.
                Err(e) if Refusal::says_gone(&e) => {}
                Err(e) => return Err(e.into()),
            }
        }
        let is_reached = daemon.account(&account.path).await?.all_files_consent().await? == "given";
        let text = library_list_text(&rows, rows.is_empty() || is_reached, &shown.prefix(account));
        match shown.alone {
            true => print!("{text}"),
            false => print!("{}", account_block(&account.label, &text)),
        }
    }
    Ok(())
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

/// Refuses before SharePoint is asked when the account has not given the consent to reach all
/// files, which its libraries need: `account consent` asks for it.
async fn require_consent(daemon: &Daemon, chosen: &Chosen) -> anyhow::Result<()> {
    let account: AccountProxy<'_> = daemon.account(&chosen.account.path).await?;
    match account.all_files_consent().await?.as_str() {
        "not-given" | "not-known" => bail!("{}", consent_first_text(&chosen.account.label, &chosen.prefix())),
        _ => Ok(()),
    }
}
