//! Start at login: an XDG autostart entry for KOneDrive in the config folder, which starts it
//! in the tray ([`Autostart`]). The entry starts the program that wrote it, wherever that is
//! installed: `/usr/bin` by a package, `~/.local/bin` by the AppImage or the developer install.
//! The choice is kept in konedriverc too, so that the first run turns it on once and never again.

use std::path::{Path, PathBuf};

use crate::konedriverc::{self, Konedriverc};

/// `program` as an `Exec=` argument (Desktop Entry spec): quoted when it holds a reserved
/// character, with `"`, `` ` ``, `$` and `\` escaped; a literal `%` is `%%`.
pub fn exec_argument(program: &str) -> String {
    const RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`";
    let quoted = if program.chars().any(|c| RESERVED.contains(c)) {
        // The string escape (\\ for \) applies before the quoting rule, so an escaped
        // character takes two backslashes, and a backslash four.
        let mut quoted = String::from("\"");
        for c in program.chars() {
            match c {
                '\\' => quoted.push_str("\\\\\\\\"),
                '"' | '`' | '$' => {
                    quoted.push_str("\\\\");
                    quoted.push(c);
                }
                c => quoted.push(c),
            }
        }
        quoted.push('"');
        quoted
    } else {
        program.to_owned()
    };
    quoted.replace('%', "%%")
}

/// The entry's text.
pub fn entry(program: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=KOneDrive\nComment=OneDrive in your file manager\nExec={} --background\n\
         Icon=folder-cloud\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec_argument(program)
    )
}

/// The autostart entry and the choice kept.
pub struct Autostart {
    pub entry_path: PathBuf,
    pub program: String,
    pub config: Konedriverc,
}

impl Autostart {
    /// The user's, for `program`: the running one, read before anything was installed over it.
    pub fn user(program: &Path) -> Self {
        Self {
            entry_path: konedriverc::config_dir().join("autostart/org.konedrive.KOneDrive.desktop"),
            program: program.to_string_lossy().into_owned(),
            config: Konedriverc::user(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.entry_path.exists()
    }

    /// Writes or removes the entry; why not, when it could not.
    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let path = &self.entry_path;
        if enabled {
            let dir = path.parent().unwrap_or(path);
            std::fs::create_dir_all(dir).map_err(|_| format!("Could not create the folder {}.", dir.display()))?;
            let temporary = path.with_extension("new");
            std::fs::write(&temporary, entry(&self.program))
                .and_then(|()| std::fs::rename(&temporary, path))
                .map_err(|error| format!("Could not write {}: {error}", path.display()))?;
        } else if path.exists() {
            std::fs::remove_file(path).map_err(|error| format!("Could not remove {}: {error}", path.display()))?;
        }
        // The choice, kept: the first run does not turn it on again.
        let _ = self.config.set_bool(konedriverc::START_AT_LOGIN, enabled);
        Ok(())
    }

    /// At each start. The first run: KOneDrive starts at login unless the user ever chose
    /// otherwise. Later: an entry that starts another program is written again for this one, so
    /// that a move between the packages and the AppImage keeps start at login working.
    pub fn apply_at_start(&self) -> Result<(), String> {
        if self.config.get(konedriverc::START_AT_LOGIN).is_none() {
            return self.set_enabled(true);
        }
        let written = std::fs::read_to_string(&self.entry_path).ok();
        if written.is_some_and(|written| written != entry(&self.program)) {
            return self.set_enabled(true);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
