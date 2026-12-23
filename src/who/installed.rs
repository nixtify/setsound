//! Apps with an entry in the menu, which have a proper name and an icon.

use std::path::Path;

use gio_unix::DesktopAppInfo;
use gtk::{gio, glib, prelude::*};

use super::{App, Picture, files, process::Process, process::plain_name};

#[derive(Clone, Debug, Default)]
pub struct Entry {
    /// The name of the file, such as `org.mozilla.firefox`.
    pub id: String,
    pub name: String,
    /// A name from the icon theme or a path.
    pub icon: String,
    /// The app ID of its windows, where it differs from the name of the file.
    pub class: String,
    pub command: String,
    pub is_hidden: bool,
    /// The folder with its own icons, if it is not installed.
    pub folder: Option<std::path::PathBuf>,
}

impl Entry {
    pub fn app(&self) -> App {
        let mut pictures = Vec::new();
        if Path::new(&self.icon).is_absolute() {
            pictures.push(Picture::File(self.icon.clone().into()));
        } else if !self.icon.is_empty() {
            pictures.extend(
                self.folder.as_deref().and_then(|folder| files::icon(folder, &self.icon)).map(Picture::File),
            );
            pictures.push(Picture::Named(self.icon.clone()));
        }
        App { name: self.name.clone(), pictures }
    }

    /// How well this entry fits to a name, from 0 for not at all.
    fn fits(&self, key: &str) -> u8 {
        let same = |text: &str| !text.is_empty() && text.eq_ignore_ascii_case(key);
        if same(&self.id) || same(&self.class) {
            return 5;
        }
        if self.id.rsplit('.').next().is_some_and(same) || same(&self.name) {
            return 4;
        }
        let mut words = self.command.split_whitespace().map(|word| word.trim_matches('"'));
        if !words.next().is_some_and(|program| same(plain_name(program))) {
            return 0;
        }
        // A command with words of its own does something special with the program, like opening one game in Steam.
        let is_special = words.any(|word| !word.starts_with(['%', '-']));
        if is_special || self.is_hidden { 1 } else { 3 }
    }
}

/// Everything that is installed. Reads many small files.
pub fn installed() -> Vec<Entry> {
    gio::AppInfo::all()
        .into_iter()
        .filter_map(|app| app.downcast::<DesktopAppInfo>().ok())
        .map(|app| Entry {
            id: app.id().map(|id| id.trim_end_matches(".desktop").to_string()).unwrap_or_default(),
            name: app.name().into(),
            icon: app.string("Icon").map(Into::into).unwrap_or_default(),
            class: app.startup_wm_class().map(Into::into).unwrap_or_default(),
            command: app.string("Exec").map(Into::into).unwrap_or_default(),
            is_hidden: app.is_nodisplay(),
            folder: None,
        })
        .collect()
}

pub fn best<'a>(entries: &'a [Entry], key: &str) -> Option<&'a Entry> {
    let mut best: Option<(u8, &Entry)> = None;
    for entry in entries {
        let fits = entry.fits(key);
        if fits > best.map_or(0, |(fits, _)| fits) {
            best = Some((fits, entry));
        }
    }
    best.map(|(_, entry)| entry)
}

/// Looks next to a running program for the entry that came with it.
pub fn beside(process: &Process, keys: &[&str]) -> Option<Entry> {
    process
        .program
        .ancestors()
        .skip(1)
        .take(4)
        // What is in there is installed, and has been searched already.
        .take_while(|folder| !["/", "/usr", "/usr/local"].map(Path::new).contains(folder))
        .map(|folder| process.outside(&folder.join("share")))
        .find_map(|share| {
            let entries: Vec<Entry> = files::list(&share.join("applications"))
                .into_iter()
                .filter(|path| path.extension().is_some_and(|end| end == "desktop"))
                .filter_map(|path| read(&path, &share))
                .collect();
            keys.iter().find_map(|key| best(&entries, key).cloned())
        })
}

fn read(path: &Path, share: &Path) -> Option<Entry> {
    let file = glib::KeyFile::new();
    file.load_from_file(path, glib::KeyFileFlags::NONE).ok()?;
    let text = |key: &str| file.string("Desktop Entry", key).map(String::from).unwrap_or_default();
    let name = file.locale_string("Desktop Entry", "Name", None).ok()?;
    Some(Entry {
        id: path.file_stem()?.to_string_lossy().into_owned(),
        name: name.into(),
        icon: text("Icon"),
        class: text("StartupWMClass"),
        command: text("Exec"),
        is_hidden: file.boolean("Desktop Entry", "NoDisplay").unwrap_or(false),
        folder: Some(share.to_path_buf()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str, command: &str, is_hidden: bool) -> Entry {
        let (id, name, command) = (id.into(), name.into(), command.into());
        Entry { id, name, command, is_hidden, ..Entry::default() }
    }

    #[test]
    fn the_app_itself_wins_over_its_helpers() {
        let entries = [
            entry("annotate", "Image Annotator", "shell msg annotate %f", true),
            entry("dev.example.Shell", "Shell", "shell --daemon", false),
            entry("A game", "A game", "steam steam://rungameid/5", false),
            entry("steam", "Steam", "steam %U", false),
        ];
        assert_eq!(best(&entries, "shell").unwrap().name, "Shell");
        assert_eq!(best(&entries, "steam").unwrap().name, "Steam");
        assert!(best(&entries, "nothing").is_none());
    }

    #[test]
    fn finds_what_a_program_brought_along() {
        let folder = std::env::temp_dir().join(format!("setsound-beside-{}", std::process::id()));
        let icons = folder.join("share/icons/hicolor/256x256/apps");
        std::fs::create_dir_all(folder.join("share/applications")).unwrap();
        std::fs::create_dir_all(&icons).unwrap();
        std::fs::write(icons.join("serein.png"), "").unwrap();
        let text = "[Desktop Entry]\nName=Serein\nExec=serein\nIcon=serein\nType=Application\n";
        std::fs::write(folder.join("share/applications/cz.viceverse.serein.desktop"), text).unwrap();
        let id = std::process::id();
        let process = Process { id, program: folder.join("bin/.serein-wrapped"), arguments: Vec::new() };
        let app = beside(&process, &["serein"]).unwrap().app();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(app.name, "Serein");
        assert!(matches!(&app.pictures[0], Picture::File(path) if path.ends_with("256x256/apps/serein.png")));
    }
}
