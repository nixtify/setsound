//! How the command and the waiting window talk: one word over a socket that only this user can reach.

use std::{env, path::PathBuf};

pub const TOGGLE: &str = "toggle";
pub const QUIT: &str = "quit";

/// The runtime folder belongs to the user alone and is emptied when they log out.
pub fn path() -> Option<PathBuf> {
    let folder = PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?);
    folder.is_absolute().then(|| folder.join(concat!(env!("CARGO_PKG_NAME"), ".sock")))
}
