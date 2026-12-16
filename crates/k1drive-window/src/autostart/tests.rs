use super::*;

#[test]
fn the_program_is_quoted_only_when_it_must_be() {
    assert_eq!(exec_argument("/usr/bin/k1drive"), "/usr/bin/k1drive");
    assert_eq!(exec_argument("/opt/my apps/k1drive"), "\"/opt/my apps/k1drive\"");
    assert_eq!(exec_argument("/opt/$x/k"), "\"/opt/\\\\$x/k\"");
    assert_eq!(exec_argument("/opt/a\\b"), "\"/opt/a\\\\\\\\b\"");
    assert_eq!(exec_argument("/opt/100%/k"), "/opt/100%%/k");
}

fn autostart(dir: &tempfile::TempDir, program: &str) -> Autostart {
    Autostart {
        entry_path: dir.path().join("autostart/io.github.kartas39.K1Drive.desktop"),
        program: program.into(),
        config: WindowSettings::at(dir.path().join("k1driverc")),
    }
}

fn exec_line(autostart: &Autostart) -> String {
    let entry = std::fs::read_to_string(&autostart.entry_path).unwrap();
    entry.lines().find(|line| line.starts_with("Exec=")).unwrap().to_owned()
}

#[test]
fn the_first_run_turns_it_on_once() {
    let dir = tempfile::tempdir().unwrap();
    let autostart = autostart(&dir, "/usr/bin/k1drive");
    autostart.apply_at_start().unwrap();
    assert!(autostart.enabled());
    assert_eq!(exec_line(&autostart), "Exec=/usr/bin/k1drive --background");
    autostart.set_enabled(false).unwrap();
    autostart.apply_at_start().unwrap();
    assert!(!autostart.enabled());
}

#[test]
fn the_entry_starts_the_program_it_was_given() {
    let dir = tempfile::tempdir().unwrap();
    let autostart = autostart(&dir, "/home/user/.local/bin/k1drive");
    autostart.set_enabled(true).unwrap();
    assert_eq!(exec_line(&autostart), "Exec=/home/user/.local/bin/k1drive --background");
}

#[test]
fn an_entry_is_retargeted_only_when_it_starts_another_program() {
    assert_eq!(retargeted(&entry("/usr/bin/k1drive"), "/usr/bin/k1drive"), None);
    let desktop_off = entry("/usr/bin/k1drive") + "Hidden=true\n";
    let moved = retargeted(&desktop_off, "/home/user/.local/bin/k1drive").unwrap();
    assert_eq!(moved, entry("/home/user/.local/bin/k1drive") + "Hidden=true\n");
    assert_eq!(retargeted("", "/usr/bin/k1drive"), Some(entry("/usr/bin/k1drive")));
}

#[test]
fn an_entry_without_exec_gets_one_and_keeps_the_rest() {
    let written = "[Desktop Entry]\nType=Application\nHidden=true\n";
    assert_eq!(
        retargeted(written, "/usr/bin/k1drive").unwrap(),
        "[Desktop Entry]\nExec=/usr/bin/k1drive --background\nType=Application\nHidden=true\n"
    );
}

#[test]
fn an_entry_for_another_program_is_written_again_for_this_one() {
    let dir = tempfile::tempdir().unwrap();
    autostart(&dir, "/usr/bin/k1drive").set_enabled(true).unwrap();
    let moved = autostart(&dir, "/home/user/.local/bin/k1drive");
    moved.apply_at_start().unwrap();
    assert_eq!(exec_line(&moved), "Exec=/home/user/.local/bin/k1drive --background");
    // Turned off, it stays off.
    moved.set_enabled(false).unwrap();
    autostart(&dir, "/usr/bin/k1drive").apply_at_start().unwrap();
    assert!(!moved.enabled());
}
