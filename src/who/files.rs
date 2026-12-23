//! Finds files in folders that may not exist.

use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn list(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> =
        fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

/// The best icon with this name below a `share` folder: one that scales, or else the largest.
pub fn icon(share: &Path, name: &str) -> Option<PathBuf> {
    let size = |folder: &Path| -> u32 {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        if name == "scalable" {
            u32::MAX
        } else {
            name.split('x').next().and_then(|size| size.parse().ok()).unwrap_or(0)
        }
    };
    let mut folders = list(&share.join("icons/hicolor"));
    folders.sort_by_key(|folder| std::cmp::Reverse(size(folder)));
    folders
        .into_iter()
        .map(|folder| folder.join("apps"))
        .chain([share.join("pixmaps")])
        .flat_map(|folder| ["svg", "png"].map(|end| folder.join(format!("{name}.{end}"))))
        .find(|path| path.is_file())
}
