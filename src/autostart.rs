//! Starts the program together with the desktop, so that the shortcut is instant from the first time on.
//!
//! This is a service of systemd that belongs to the graphical session. Desktops that do not have such a session have
//! to start `setsound --background` themselves.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, Result, ensure};

use crate::{NAME, paths, util};

const SESSION: &str = "graphical-session.target";
/// Tells our own file from one that somebody else wrote. Theirs stays as it is.
const MARK: &str = "# Written by setsound. \"Keep ready\" in its settings adds and removes this file.";

/// What came of the wish to start with the desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Autostart {
    Works,
    /// The program was started from somewhere without being installed.
    NotInstalled,
    /// This desktop does not start services.
    NoSession,
}

/// What the settings say now, while an earlier change may still be on its way.
static WANTED: AtomicBool = AtomicBool::new(false);
static TURN: Mutex<()> = Mutex::new(());

pub fn want(wanted: bool) {
    WANTED.store(wanted, Ordering::SeqCst);
}

/// Does what was wanted last. It waits for systemd, so it belongs on another thread. Says nothing if the program should
/// not start with the desktop.
pub fn settle() -> Result<Option<Autostart>> {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let wanted = WANTED.load(Ordering::SeqCst);
    Ok(wanted.then_some(set(wanted)?))
}

/// Adds or removes the service.
fn set(wanted: bool) -> Result<Autostart> {
    let file = paths::config_home().join("systemd/user").join(service());
    let current = fs::read_to_string(&file).ok();
    let is_ours = current.as_ref().is_none_or(|text| text.starts_with(MARK));
    if !wanted {
        if current.is_some() && is_ours {
            // Before the file goes, because systemd reads there what it has to undo.
            let _ = systemctl(&["disable", &service()]);
            fs::remove_file(&file).with_context(|| format!("Cannot remove {}", file.display()))?;
            let _ = systemctl(&["daemon-reload"]);
        }
        return Ok(Autostart::Works);
    }
    if systemctl(&["is-active", SESSION]).is_err() {
        return Ok(Autostart::NoSession);
    }
    if !is_ours {
        return Ok(Autostart::Works);
    }
    let Some(command) = env::var_os("PATH").and_then(|path| installed(env::split_paths(&path))) else {
        // Perhaps the path is only different here, so what worked before stays.
        return Ok(if current.is_some() { Autostart::Works } else { Autostart::NotInstalled });
    };
    let text = unit(&command);
    if current.as_ref() != Some(&text) {
        util::write_atomic(&file, text.as_bytes(), 0o644)?;
        if let Err(error) = systemctl(&["enable", &service()]) {
            // The next start would take the file for a sign that all is well.
            let _ = fs::remove_file(&file);
            return Err(error);
        }
    }
    Ok(Autostart::Works)
}

fn service() -> String {
    format!("{NAME}.service")
}

/// The command as people start it. What it links to changes with every update.
fn installed(folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    folders
        .filter(|folder| folder.is_absolute() && !is_temporary(folder))
        .map(|folder| folder.join(NAME))
        .find(|path| path.is_file())
}

/// `nix run` and `nix shell` put the program into the path for a moment, from where it can vanish at any time.
fn is_temporary(folder: &Path) -> bool {
    folder.starts_with("/nix/store")
}

fn unit(command: &Path) -> String {
    let command = command.display().to_string().replace('\\', r"\\").replace('"', "\\\"");
    let command = command.replace('%', "%%").replace('$', "$$");
    format!(
        "{MARK}
[Unit]
Description=Quick sound settings
PartOf={SESSION}
After={SESSION}
ConditionEnvironment=WAYLAND_DISPLAY

[Service]
ExecStart=\"{command}\" --background
Restart=on-failure

[Install]
WantedBy={SESSION}
"
    )
}

fn systemctl(arguments: &[&str]) -> Result<()> {
    let status = Command::new("systemctl")
        .arg("--user")
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("Cannot start systemctl")?;
    ensure!(status.success(), "systemctl --user {} did not work", arguments.join(" "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unusual_paths_survive() {
        let text = unit(Path::new("/home/a b/100%/$x/setsound"));
        assert!(text.contains("ExecStart=\"/home/a b/100%%/$$x/setsound\" --background\n"));
        assert!(text.starts_with(MARK));
    }

    #[test]
    fn only_lasting_places_count() {
        let folder = env::temp_dir().join(format!("{NAME}-path-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(NAME), "").unwrap();
        let folders = ["/nix/store/x/bin".into(), "relative".into(), folder.clone()];
        assert_eq!(installed(folders.into_iter()), Some(folder.join(NAME)));
        fs::remove_dir_all(folder).unwrap();
    }
}
