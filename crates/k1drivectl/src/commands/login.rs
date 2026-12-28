use std::time::Duration;

use anyhow::{anyhow, bail, Context};
use k1drive_dbus::accounts::AccountProxy;
use k1drivectl::text::accounts::{device_code_text, signed_out_text};
use k1drivectl::text::refusals::{explain_account_error, AccountAction};

use super::browser::{device_code_wait, open_browser, spawn_browser};
use crate::daemon::Daemon;
use crate::wait;

/// How long a command waits for a sign-in in the browser ([`device_code_wait`] for one with a
/// device code).
pub(crate) const SIGN_IN_WAIT: Duration = Duration::from_secs(6 * 60);

/// `login`: the chosen account's sign-in, for an account that is signed out, in the
/// browser or, with `device_code`, on any device. It adds none: with no account at all it is
/// refused, and the refusal names `account add`.
pub(crate) async fn login(daemon: &Daemon, option: Option<&str>, device_code: bool) -> anyhow::Result<()> {
    // An unreadable configuration first, then a name that fits no account, several accounts
    // and none named, or no account at all.
    let chosen = daemon.chosen(option).await?.account;
    let proxy = daemon.account(&chosen.path).await?;
    let explain = |e: zbus::Error| anyhow!(explain_account_error(AccountAction::SignIn(&chosen.label), &e));
    let wait = if device_code {
        let (code, address, expires_in) = proxy.begin_sign_in_with_device_code().await.map_err(explain)?;
        print!("{}", device_code_text(&format!("To sign {} in", chosen.label), &code, &address, expires_in));
        device_code_wait(expires_in)
    } else {
        let url = proxy.begin_sign_in().await.map_err(explain)?;
        let company = chosen.service.company();
        if open_browser() {
            println!(
                "Opening the {company} sign-in page for {} in your browser. If it does not open, visit:\n\n  {url}\n",
                chosen.label
            );
            spawn_browser(&url);
        } else {
            println!("Sign {} in on the {company} sign-in page. Open this address in a browser:\n\n  {url}\n", chosen.label);
        }
        SIGN_IN_WAIT
    };

    // An uncached proxy: the wait loop polls `State` directly rather than watching
    // `StateChanged`, so it never misses a transition the signal stream coalesced away.
    let wait_proxy = AccountProxy::builder(&daemon.connection)
        .path(chosen.path.clone())
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?;

    tokio::select! {
        result = tokio::time::timeout(wait, wait::wait_for_sign_in(&wait_proxy)) => {
            result.context("timed out")??;
        }
        _ = tokio::signal::ctrl_c() => {
            proxy.cancel_sign_in().await?;
            bail!("cancelled");
        }
    }
    match wait_proxy.email().await.unwrap_or_default() {
        email if email.is_empty() => println!("Signed in to {}.", chosen.label),
        email => println!("Signed in to {} as {email}.", chosen.label),
    }
    Ok(())
}

/// `logout`: signs the chosen account out, and with it every other drive of the same person
/// (`Account.SignOut`), which are named.
pub(crate) async fn logout(daemon: &Daemon, option: Option<&str>) -> anyhow::Result<()> {
    let chosen = daemon.chosen(option).await?.account;
    let others: Vec<_> = daemon.accounts().await?.into_iter().filter(|account| account.path != chosen.path).collect();
    let mut signed_in = Vec::new();
    for other in others {
        if !is_signed_out(daemon, &other.path).await {
            signed_in.push(other);
        }
    }
    let result = daemon.account(&chosen.path).await?.sign_out().await;
    result.map_err(|e| anyhow!(explain_account_error(AccountAction::SignOut(&chosen.label), &e)))?;
    let mut along = Vec::new();
    for other in signed_in {
        if is_signed_out(daemon, &other.path).await {
            along.push(other.label);
        }
    }
    print!("{}", signed_out_text(&chosen.label, &along));
    Ok(())
}

/// Whether the account at `path` is signed out; not one that cannot be read, as one removed.
async fn is_signed_out(daemon: &Daemon, path: &zbus::OwnedObjectPath) -> bool {
    let read = async { daemon.account(path).await?.state().await };
    read.await.is_ok_and(|state| state == "signed-out")
}
