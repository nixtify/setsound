//! User settings, stored as TOML in the program's folder below `~/.config`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{NAME, paths, util};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowMode {
    /// Floats above everything, like a panel of the shell.
    #[default]
    Overlay,
    Window,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Auto,
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corners {
    #[default]
    Auto,
    Square,
    Rounded,
    Extra,
}

/// How the window comes and goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Animation {
    #[default]
    Scale,
    Fade,
    Slide,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Devices and apps in two columns.
    #[default]
    Columns,
    /// Upright sliders side by side.
    Mixer,
}

/// How much of the monitor the window takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ui {
    /// Starts with the desktop and waits, so that the shortcut opens the window at once.
    pub ready: bool,
    pub animation: Animation,
    pub window: WindowMode,
    pub appearance: Appearance,
    pub corners: Corners,
    /// The size of the window, which has nothing to do with the size of what is in it.
    pub size: Size,
    /// The size of text and controls in percent; 0 follows the monitor.
    pub scale: u32,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            ready: true,
            animation: Animation::default(),
            window: WindowMode::default(),
            appearance: Appearance::default(),
            corners: Corners::default(),
            size: Size::default(),
            scale: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub layout: Layout,
    /// Sliders go up to 150%.
    pub loud: bool,
    /// Names of apps that are not shown.
    pub hidden: Vec<String>,
}

/// Where the player stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Off,
    #[default]
    Left,
    Right,
}

/// What is in the middle of the monitor while there is a player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Center {
    Sound,
    /// The sound and the player together.
    #[default]
    Both,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cover {
    #[default]
    Record,
    Disc,
    Rounded,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Progress {
    #[default]
    Wave,
    Bar,
    Dots,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    pub place: Place,
    pub center: Center,
    pub cover: Cover,
    pub progress: Progress,
}

/// Missing settings take their default, so old files keep working.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub sound: Sound,
    pub player: Player,
    pub ui: Ui,
}

impl Settings {
    pub fn path() -> PathBuf {
        paths::config_dir().join("config.toml")
    }

    pub fn load() -> Result<Self> {
        Self::load_from(&Self::path())
    }

    fn load_from(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => {
                toml::from_str(&text).with_context(|| format!("Invalid settings in {}", path.display()))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error).with_context(|| format!("Cannot read {}", path.display())),
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    fn save_to(&self, path: &Path) -> Result<()> {
        if managed(path) {
            anyhow::bail!("Settings are managed by Nix, so this change only lasts until {NAME} closes");
        }
        // A typo makes the program start with the defaults. They must not wipe out what was in there.
        if path.exists() && Self::load_from(path).is_err() {
            let copy = path.with_extension("toml.bak");
            fs::copy(path, &copy).with_context(|| format!("Cannot write {}", copy.display()))?;
        }
        util::write_atomic(path, toml::to_string_pretty(self)?.as_bytes(), 0o600)
    }
}

/// Home Manager links generated files into the read-only Nix store.
fn managed(path: &Path) -> bool {
    fs::canonicalize(path).is_ok_and(|target| target.starts_with("/nix/store"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_files_use_defaults() {
        let settings: Settings = toml::from_str("[ui]\nscale = 110").unwrap();
        assert_eq!(settings.ui.scale, 110);
        assert_eq!(settings.ui.corners, Corners::Auto);
        assert!(settings.ui.ready);
    }

    #[test]
    fn unreadable_settings_are_kept() {
        let folder = std::env::temp_dir().join(format!("{NAME}-config-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("config.toml");
        fs::write(&path, "[ui]\nscale = big").unwrap();
        assert!(Settings::load_from(&path).is_err());
        Settings::default().save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), Settings::default());
        assert_eq!(fs::read_to_string(folder.join("config.toml.bak")).unwrap(), "[ui]\nscale = big");
        fs::remove_dir_all(folder).unwrap();
    }
}
