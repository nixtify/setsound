//! The command behind the shortcut. It nudges the waiting window, or starts it if there is none.

mod signal;

use std::{
    env,
    io::Write,
    os::unix::{net::UnixStream, process::CommandExt},
    path::PathBuf,
    process::{Command, ExitCode},
};

const HELP: &str = "\
Quick sound settings

Usage: setsound [OPTION]

Without an option, the panel opens, or closes if it is open.

  --background  Get ready without opening anything
  --quit        End the program in the background
  --version     Show the version
  --help        Show this help";

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] if send(signal::TOGGLE) => ExitCode::SUCCESS,
        [] => start(&[]),
        ["--background"] if someone_listens() => ExitCode::SUCCESS,
        ["--background"] => start(&["--background"]),
        ["--quit"] => {
            send(signal::QUIT);
            ExitCode::SUCCESS
        }
        ["--version"] => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["--help" | "-h"] => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{HELP}");
            ExitCode::FAILURE
        }
    }
}

/// Tells the waiting window something. Says whether there is one.
fn send(word: &str) -> bool {
    let Some(mut stream) = signal::path().and_then(|path| UnixStream::connect(path).ok()) else {
        return false;
    };
    stream.write_all(word.as_bytes()).is_ok()
}

/// Whether a window is waiting, without disturbing it.
fn someone_listens() -> bool {
    signal::path().is_some_and(|path| UnixStream::connect(path).is_ok())
}

/// Becomes the window. This only returns if that did not work.
fn start(arguments: &[&str]) -> ExitCode {
    let error = Command::new(panel()).args(arguments).exec();
    eprintln!("Cannot start {}: {error}", panel().display());
    ExitCode::FAILURE
}

/// The window's program is next to this one, or in `libexec` once it is installed.
fn panel() -> PathBuf {
    let name = "setsound-panel";
    let Ok(own) = env::current_exe() else { return name.into() };
    let Some(folder) = own.parent() else { return name.into() };
    [folder.join(name), folder.join("../libexec").join(name)]
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| name.into())
}
