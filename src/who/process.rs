//! What Linux knows about a running program.

use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Process {
    pub id: u32,
    pub program: PathBuf,
    pub arguments: Vec<String>,
}

impl Process {
    pub fn read(id: u32) -> Option<Self> {
        let folder = PathBuf::from(format!("/proc/{id}"));
        let program = fs::read_link(folder.join("exe")).ok()?;
        let arguments = fs::read(folder.join("cmdline")).ok()?;
        let arguments = arguments
            .split(|byte| *byte == 0)
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect();
        Some(Self { id, program, arguments })
    }

    /// All programs of this user. Others cannot be read anyway.
    pub fn all() -> impl Iterator<Item = Self> {
        fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|folder| folder.file_name().to_str()?.parse().ok())
            .filter_map(Self::read)
    }

    /// Whether this is the program that a sound claims to come from. Numbers get used again.
    pub fn fits(&self, binary: &str) -> bool {
        binary.is_empty() || self.names().iter().any(|name| name == plain_name(binary))
    }

    /// What the program is called on disk and what it was called by.
    pub fn names(&self) -> Vec<String> {
        let called = self.arguments.first().map(|name| plain_name(name)).unwrap_or_default();
        let mut names = vec![plain_name(&self.program.to_string_lossy()).to_string(), called.to_string()];
        names.retain(|name| !name.is_empty());
        names.dedup();
        names
    }

    /// This process and those above it that run the same program.
    pub fn family(&self) -> Vec<u32> {
        let mut family = vec![self.id];
        while let Some(above) = family.last().and_then(|id| parent(*id)).and_then(Self::read)
            && above.program == self.program
            && family.len() < 16
        {
            family.push(above.id);
        }
        family
    }

    pub fn variable(&self, name: &str) -> Option<String> {
        let all = fs::read(format!("/proc/{}/environ", self.id)).ok()?;
        all.split(|byte| *byte == 0).find_map(|entry| {
            let entry = String::from_utf8_lossy(entry);
            entry.split_once('=').filter(|(key, _)| *key == name).map(|(_, value)| value.to_string())
        })
    }

    /// Turns a path that this process sees into one that everybody sees. Containers have folders of their own.
    pub fn outside(&self, path: &Path) -> PathBuf {
        let Ok(rest) = path.strip_prefix("/") else { return path.to_path_buf() };
        let inside = Path::new("/proc").join(self.id.to_string()).join("root").join(rest);
        let identity = |path: &Path| fs::metadata(path).ok().map(|file| (file.dev(), file.ino()));
        // The plain path is better if it leads to the same place, because it outlives the process.
        if identity(path).is_some() && identity(path) == identity(&inside) {
            path.to_path_buf()
        } else {
            inside
        }
    }

    /// The file with this name that the process has loaded.
    pub fn loaded(&self, name: &str) -> Option<PathBuf> {
        let maps = fs::read_to_string(format!("/proc/{}/maps", self.id)).ok()?;
        maps.lines()
            // Address, rights, offset, device and inode come before the path, which may have spaces.
            .filter_map(|line| line.find('/').map(|start| Path::new(&line[start..])))
            .find(|path| {
                path.file_name().is_some_and(|file| file.to_string_lossy().eq_ignore_ascii_case(name))
            })
            .map(|path| self.outside(path))
    }
}

fn parent(id: u32) -> Option<u32> {
    let status = fs::read_to_string(format!("/proc/{id}/status")).ok()?;
    status.lines().find_map(|line| line.strip_prefix("PPid:"))?.trim().parse().ok()
}

/// The name of a program without its folder. Nix starts many of them as `.name-wrapped`.
pub fn plain_name(program: &str) -> &str {
    let name = program.trim_end_matches(" (deleted)").rsplit(['/', '\\']).next().unwrap_or(program);
    name.strip_prefix('.').and_then(|name| name.strip_suffix("-wrapped")).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_programs() {
        assert_eq!(plain_name("/nix/store/abc-serein/bin/.serein-wrapped"), "serein");
        assert_eq!(plain_name(r"Z:\games\Zero.exe"), "Zero.exe");
        assert_eq!(plain_name("mpv"), "mpv");
    }

    #[test]
    fn reads_itself() {
        let own = Process::read(std::process::id()).unwrap();
        assert!(own.fits("") && !own.fits("something-else"));
        assert_eq!(own.family()[0], own.id);
        let program = own.program.file_name().unwrap().to_string_lossy().into_owned();
        assert!(own.fits(&program));
        assert!(own.loaded(&program).is_some_and(|path| path.exists()));
        assert!(own.variable("PATH").is_some());
    }
}
