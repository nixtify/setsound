//! Finds out which app is behind a sound.
//!
//! What a sound says about itself is often useless: the name of a library, of an audio plugin or of Wine. The process
//! behind it knows better, and so do its window and the list of installed apps. Reading all of that takes a moment, so
//! `identify` belongs on another thread.

mod files;
mod game;
mod installed;
mod process;
mod windows;

use std::path::PathBuf;

pub use installed::{Entry, installed};
use process::Process;
use windows::Window;

/// What is known about the origin of a sound. Every part can be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Clues {
    /// The app according to Flatpak, which cannot be wrong.
    pub sandbox: String,
    pub id: String,
    pub icon: String,
    pub binary: String,
    pub name: String,
    /// What is playing, such as the title of a song or a page.
    pub media: String,
    pub process: Option<u32>,
}

impl Clues {
    /// Fills gaps with what the connection of the app says.
    pub fn complete(&mut self, client: &Self) {
        let fill = |own: &mut String, other: &String| {
            if own.is_empty() {
                own.clone_from(other);
            }
        };
        fill(&mut self.sandbox, &client.sandbox);
        fill(&mut self.id, &client.id);
        fill(&mut self.icon, &client.icon);
        fill(&mut self.binary, &client.binary);
        fill(&mut self.name, &client.name);
        self.process = self.process.or(client.process);
    }

    /// Everything but the title, which changes with every song.
    pub fn origin(&self) -> Self {
        Self { media: String::new(), ..self.clone() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    /// The first one that can be shown is the right one.
    pub pictures: Vec<Picture>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    /// From the icon theme.
    Named(String),
    File(PathBuf),
    /// Red, green, blue and opacity of every pixel.
    Pixels {
        width: u32,
        height: u32,
        data: Vec<u8>,
    },
}

/// Finds the name and the picture that people know. It reads files and asks the desktop for its windows.
pub fn identify(clues: &Clues, installed: &[Entry]) -> App {
    // Flatpak apps count their processes for themselves, so that number would lead to somebody else.
    let process = clues.process.filter(|_| clues.sandbox.is_empty()).and_then(Process::read);
    let process = process.filter(|process| process.fits(&clues.binary));
    if let Some(program) = game::program(clues, process.as_ref()) {
        return game::identify(&program, process.as_ref(), &windows::open());
    }
    let window = process.as_ref().and_then(|process| window_of(process, &windows::open()));
    find(clues, process.as_ref(), window.as_ref(), installed)
}

/// Only what the app says about itself, for when nothing else can be found out.
pub fn by_word(clues: &Clues) -> App {
    find(clues, None, None, &[])
}

/// Browsers and the like play sound in a helper process, while the window belongs to the main one.
fn window_of(process: &Process, windows: &[Window]) -> Option<Window> {
    process.family().into_iter().find_map(|id| windows.iter().find(|window| window.process == id).cloned())
}

/// Programs that run other programs. Their name says nothing.
const RUNTIMES: [&str; 11] =
    ["electron", "java", "python", "python3", "node", "bash", "sh", "env", "bwrap", "flatpak", "gjs"];

fn find(clues: &Clues, process: Option<&Process>, window: Option<&Window>, installed: &[Entry]) -> App {
    let window_id = window.map(|window| window.app_id.as_str()).unwrap_or_default();
    let mut programs: Vec<String> = process.map(Process::names).unwrap_or_default();
    programs.push(process::plain_name(&clues.binary).to_string());
    programs.retain(|name| !name.is_empty() && !RUNTIMES.contains(&name.to_lowercase().as_str()));

    // From what cannot be wrong to what is only likely.
    let mut keys = vec![clues.sandbox.as_str(), window_id];
    keys.extend(programs.iter().map(String::as_str));
    keys.extend([clues.id.as_str(), clues.icon.as_str(), clues.name.as_str()]);
    let mut known = Vec::new();
    keys.retain(|key| {
        !key.is_empty() && !known.contains(key) && {
            known.push(*key);
            true
        }
    });

    if let Some(entry) = keys.iter().find_map(|key| installed::best(installed, key)) {
        return entry.app();
    }
    // An AppImage or a program from the Nix store brings along what others install.
    if let Some(entry) = process.and_then(|process| installed::beside(process, &keys)) {
        return entry.app();
    }
    let name = said_name(&clues.name)
        .or_else(|| programs.first().map(|name| readable(name)))
        .or_else(|| window.map(|window| window.title.clone()).filter(|title| !title.is_empty()))
        .or_else(|| Some(clues.media.clone()).filter(|media| !media.is_empty()))
        .unwrap_or_else(|| "Unknown app".into());
    let mut pictures: Vec<Picture> = keys.iter().map(|key| Picture::Named(key.to_lowercase())).collect();
    pictures.dedup();
    App { name, pictures }
}

/// What the app calls itself, unless that is the name of a library with a number behind it.
fn said_name(name: &str) -> Option<String> {
    // "PipeWire ALSA [player]" and "ALSA plug-in [player]"
    if let Some(inner) = name.strip_suffix(']').and_then(|name| name.split_once('[')) {
        return Some(readable(process::plain_name(inner.1))).filter(|name| !name.is_empty());
    }
    // Browsers that are based on Chromium add this while they use a microphone.
    let name = name.strip_suffix(" input").unwrap_or(name);
    let is_cryptic = name.is_empty()
        || name.contains("pulseaudio")
        || name.contains("alsa")
        || name
            .rsplit('-')
            .next()
            .is_some_and(|end| end.len() > 1 && end.chars().all(|sign| sign.is_ascii_digit()));
    (!is_cryptic).then(|| name.to_string())
}

/// "ZenlessZoneZero" becomes "Zenless Zone Zero", and "my-player" becomes "My player".
fn readable(name: &str) -> String {
    let signs: Vec<char> =
        name.chars().map(|sign| if matches!(sign, '_' | '-') { ' ' } else { sign }).collect();
    let mut words = String::new();
    for (index, sign) in signs.iter().enumerate() {
        let before = index.checked_sub(1).map(|index| signs[index]);
        let after = signs.get(index + 1);
        let starts_word = sign.is_uppercase()
            && before.is_some_and(|before| {
                before.is_lowercase()
                    || (before.is_uppercase() && after.is_some_and(|after| after.is_lowercase()))
            });
        if starts_word {
            words.push(' ');
        }
        if index == 0 { words.extend(sign.to_uppercase()) } else { words.push(*sign) }
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str) -> Entry {
        Entry { id: id.into(), name: name.into(), icon: format!("{id}-icon"), ..Entry::default() }
    }

    fn process(program: &str) -> Process {
        Process { id: 7, program: format!("/opt/x/{program}").into(), arguments: Vec::new() }
    }

    #[test]
    fn the_window_knows_what_the_library_hides() {
        let clues = Clues { name: "cpal-pulseaudio-4242".into(), ..Clues::default() };
        let window = Window { process: 7, app_id: "cz.viceverse.serein".into(), title: "general".into() };
        let installed = [entry("cz.viceverse.serein", "Serein")];
        let app = find(&clues, Some(&process("serein")), Some(&window), &installed);
        assert_eq!(app.name, "Serein");
        assert_eq!(app.pictures, [Picture::Named("cz.viceverse.serein-icon".into())]);
    }

    #[test]
    fn a_cryptic_name_is_never_shown() {
        let clues = Clues { name: "cpal-pulseaudio-4242".into(), ..Clues::default() };
        assert_eq!(find(&clues, Some(&process(".serein-wrapped")), None, &[]).name, "Serein");
        assert_eq!(find(&clues, None, None, &[]).name, "Unknown app");
    }

    #[test]
    fn a_runtime_is_not_the_app() {
        let clues = Clues { name: "vesktop".into(), binary: "electron".into(), ..Clues::default() };
        let installed = [entry("electron", "Wrong"), entry("vesktop", "Vesktop")];
        assert_eq!(find(&clues, Some(&process("electron")), None, &installed).name, "Vesktop");
    }

    #[test]
    fn names_become_readable() {
        assert_eq!(readable("ZenlessZoneZero"), "Zenless Zone Zero");
        assert_eq!(readable("HDRPlayer"), "HDR Player");
        assert_eq!(readable("my-player"), "My player");
        assert_eq!(said_name("ALSA plug-in [cava]").as_deref(), Some("Cava"));
        assert_eq!(said_name("Helium").as_deref(), Some("Helium"));
        assert_eq!(said_name("Helium input").as_deref(), Some("Helium"));
        assert_eq!(said_name("cpal-pulseaudio-99"), None);
    }

    #[test]
    fn gaps_are_filled_by_the_connection() {
        let mut stream = Clues { media: "Song".into(), ..Clues::default() };
        stream.complete(&Clues { name: "Player".into(), process: Some(3), ..Clues::default() });
        assert_eq!(
            (stream.name.as_str(), stream.process, stream.media.as_str()),
            ("Player", Some(3), "Song")
        );
    }
}
