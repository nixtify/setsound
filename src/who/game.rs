//! Games and other programs for Windows. Their files contain a proper name and an icon.

use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

use pelite::{FileMap, PeFile, resources::Resources};

use super::{App, Clues, Picture, process::Process, process::plain_name, readable, windows::Window};

/// What engines and installers write into the files of the games made with them.
const PLACEHOLDERS: [&str; 6] = ["unity", "unreal", "bootstrap", "launcher", "setup", "windows"];

/// The file name of the program, if it is one for Windows. Newer versions of Wine leave the ending out of the name.
pub fn program(clues: &Clues, process: Option<&Process>) -> Option<String> {
    let is_program = |name: &&str| name.to_lowercase().ends_with(".exe");
    let called = process.and_then(|process| process.arguments.first()).map(|name| plain_name(name));
    if let Some(name) = called.into_iter().chain([clues.name.as_str(), &clues.binary]).find(is_program) {
        return Some(name.to_string());
    }
    clues.binary.starts_with("wine").then(|| format!("{}.exe", clues.name))
}

pub fn identify(program: &str, process: Option<&Process>, windows: &[Window]) -> App {
    // Without a number that can be trusted, look for the program itself.
    let found = || Process::all().find(|process| runs(process, program));
    let process = process.cloned().or_else(found);
    let steam = process.as_ref().and_then(steam_game);
    let file = process.as_ref().and_then(|process| process.loaded(program));
    let (product, picture) = file.as_deref().and_then(read).unwrap_or_default();
    let title = process.as_ref().and_then(|process| {
        windows.iter().find(|window| window.process == process.id).map(|window| window.title.clone())
    });
    let plain = plain_name(program);
    let plain = plain.get(..plain.len().saturating_sub(4)).filter(|name| !name.is_empty()).unwrap_or(plain);

    let name = steam
        .as_ref()
        .and_then(|game| game.name.clone())
        .or_else(|| product.filter(|name| is_real_name(name)).map(|name| readable(&name)))
        // A title can change at any time, but it is only used if it is the name.
        .or_else(|| title.filter(|title| same_letters(title, plain)))
        .unwrap_or_else(|| readable(plain));
    let mut pictures: Vec<Picture> =
        steam.map(|game| Picture::Named(format!("steam_icon_{}", game.id))).into_iter().collect();
    pictures.extend(picture);
    App { name, pictures }
}

/// Wine passes on the path of the program as it looks in Windows.
fn runs(process: &Process, program: &str) -> bool {
    process.arguments.iter().any(|argument| plain_name(argument).eq_ignore_ascii_case(program))
        && process.loaded(program).is_some()
}

fn is_real_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    name.trim().len() > 1 && !PLACEHOLDERS.iter().any(|word| lower.contains(word))
}

fn same_letters(one: &str, other: &str) -> bool {
    let letters = |text: &str| -> String {
        text.chars().filter(|sign| sign.is_alphanumeric()).flat_map(char::to_lowercase).collect()
    };
    letters(one) == letters(other)
}

struct SteamGame {
    id: String,
    name: Option<String>,
}

fn steam_game(process: &Process) -> Option<SteamGame> {
    let id = process
        .variable("SteamAppId")
        .filter(|id| id != "0" && id.chars().all(|sign| sign.is_ascii_digit()))?;
    // `steamapps/compatdata/ID` belongs to the game that `steamapps/appmanifest_ID.acf` describes.
    let data = PathBuf::from(process.variable("STEAM_COMPAT_DATA_PATH")?);
    let manifest = data.parent()?.parent()?.join(format!("appmanifest_{id}.acf"));
    let name = fs::read_to_string(manifest).ok().and_then(|text| manifest_name(&text));
    Some(SteamGame { id, name })
}

/// Finds `"name"  "The Game"`.
fn manifest_name(manifest: &str) -> Option<String> {
    manifest.lines().find_map(|line| {
        let mut parts = line.trim().split('"').filter(|part| !part.trim().is_empty());
        (parts.next()? == "name").then(|| parts.next().map(str::to_string)).flatten()
    })
}

fn read(path: &Path) -> Option<(Option<String>, Option<Picture>)> {
    let map = FileMap::open(path).ok()?;
    let resources = PeFile::from_bytes(&map).ok()?.resources().ok()?;
    Some((product_name(&resources), icon(&resources)))
}

fn product_name(resources: &Resources) -> Option<String> {
    let version = resources.version_info().ok()?;
    let language = *version.translation().first()?;
    ["ProductName", "FileDescription"]
        .into_iter()
        .filter_map(|key| version.value(language, key))
        .map(|name| name.trim_matches(['\0', ' ']).to_string())
        .find(|name| is_real_name(name))
}

/// The first icon is the one that Windows shows. It comes in several sizes, of which the largest is the clearest.
fn icon(resources: &Resources) -> Option<Picture> {
    let (_, group) = resources.icons().next()?.ok()?;
    let mut bytes = Vec::new();
    group.write(&mut bytes).ok()?;
    let icons = ico::IconDir::read(Cursor::new(bytes)).ok()?;
    let largest = icons.entries().iter().max_by_key(|icon| (icon.width(), icon.bits_per_pixel()))?;
    let image = largest.decode().ok()?;
    Some(Picture::Pixels { width: image.width(), height: image.height(), data: image.rgba_data().to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_are_named_after_their_file_if_nothing_else_is_known() {
        let app = identify("DoesNotRunAnywhere.exe", None, &[]);
        assert_eq!(app, App { name: "Does Not Run Anywhere".into(), pictures: Vec::new() });
    }

    #[test]
    fn finds_the_program_behind_wine() {
        let clues =
            |name: &str, binary: &str| Clues { name: name.into(), binary: binary.into(), ..Clues::default() };
        assert_eq!(program(&clues("Zero.exe", ""), None).unwrap(), "Zero.exe");
        assert_eq!(program(&clues("Zero", "wine-preloader"), None).unwrap(), "Zero.exe");
        let process =
            Process { id: 1, program: "/wine".into(), arguments: vec![r"Z:\\My Games\\Zero.exe".into()] };
        assert_eq!(program(&clues("Zero", ""), Some(&process)).unwrap(), "Zero.exe");
        assert!(program(&clues("Firefox", "firefox"), None).is_none());
    }

    #[test]
    fn placeholders_are_not_names() {
        assert!(!is_real_name("BootstrapPackagedGame"));
        assert!(is_real_name("Zenless Zone Zero"));
        assert!(same_letters("Zenless Zone Zero", "ZenlessZoneZero"));
    }

    #[test]
    fn steam_manifests() {
        assert_eq!(
            manifest_name("\"AppState\"\n{\n\t\"appid\"\t\t\"5\"\n\t\"name\"\t\t\"A Game\"\n}").unwrap(),
            "A Game"
        );
    }
}
