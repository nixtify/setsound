//! The window. `main.rs` starts it and wakes it up.

mod autostart;
mod config;
mod cover;
mod groups;
mod listener;
mod media;
mod paths;
mod server;
mod signal;
mod sound;
mod theme;
mod ui;
mod util;
mod who;

use std::process::ExitCode;

/// Names the program's folders and how it introduces itself.
pub const NAME: &str = env!("CARGO_PKG_NAME");
/// The same as the names of the files in `data/`.
pub const ID: &str = "io.github.nixtify.setsound";

fn main() -> ExitCode {
    ui::run(std::env::args().any(|argument| argument == "--background"))
}
