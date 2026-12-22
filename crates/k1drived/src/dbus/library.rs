//! `io.github.kartas39.K1Drive.Library` (`dbus/io.github.kartas39.K1Drive.Library.xml`): which
//! SharePoint document library an object is. Nothing of it changes while it is there.

use std::sync::Arc;

use zbus::interface;
use zbus::OwnedObjectPath;

pub(crate) struct Library {
    pub(crate) library: Arc<crate::daemon::manager::Library>,
}

#[interface(name = "io.github.kartas39.K1Drive.Library")]
impl Library {
    #[zbus(property(emits_changed_signal = "const"))]
    async fn id(&self) -> String {
        self.library.entry.id.to_string()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn account(&self) -> OwnedObjectPath {
        self.library.account.clone()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn name(&self) -> String {
        self.library.entry.name.clone()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn site(&self) -> String {
        self.library.entry.site.clone()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn web_url(&self) -> String {
        self.library.entry.web_url.clone()
    }
}
