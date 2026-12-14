//! How each transfer that was listed ended, told as it ends: what `dbus::signals` sends as
//! `Transfers.DownloadEnded` and `UploadEnded`.
//!
//! **State owned:** none but the channel. Told by whoever lists the transfer: a download's
//! entry of `Transfers` as it goes (`TransferEntry::end`, and its drop), an upload by the
//! plan's task as it settles the step (`SyncPlanTask::settle_steps`). Each is told once,
//! and only of a transfer the bus could list: a client ends what it shows by this, never by
//! the transfer leaving the list.

use konedrive_dbus::TransferOutcome;
use tokio::sync::broadcast;

/// Which list a transfer was in: `Transfers.Downloads` or `Transfers.Uploads`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Download,
    Upload,
}

/// A transfer that left its list, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransferEnd {
    pub(crate) direction: Direction,
    /// Its id in the list.
    pub(crate) id: u64,
    /// The full path it was listed under last.
    pub(crate) path: String,
    pub(crate) outcome: TransferOutcome,
    /// Why, as the signal spells it: a `DownloadFailure`'s code, a `Reason` as stored; empty
    /// where there is nothing to say.
    pub(crate) reason: String,
}

/// The ends of one account's transfers, both ways.
#[derive(Clone)]
pub struct TransferEnds {
    tx: broadcast::Sender<TransferEnd>,
}

impl Default for TransferEnds {
    fn default() -> Self {
        Self { tx: broadcast::channel(1024).0 }
    }
}

impl TransferEnds {
    /// Tells `end` to whoever listens.
    pub(crate) fn tell(&self, end: TransferEnd) {
        // Nobody listening is not an error: a daemon with no bus, a test.
        let _ = self.tx.send(end);
    }

    /// Every end told from now on.
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<TransferEnd> {
        self.tx.subscribe()
    }
}
