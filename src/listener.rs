//! The waiting window's end of the socket.

use std::{
    fs,
    io::{self, Read},
    os::unix::net::UnixListener,
    time::Duration,
};

use crate::signal::path;

/// Passes on every word that arrives. Only call this in the one process that owns the window.
pub fn listen(heard: impl Fn(String) + Send + 'static) -> io::Result<()> {
    let path = path().ok_or(io::ErrorKind::NotFound)?;
    // Left behind by a process that did not end properly.
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(path)?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let mut word = String::new();
            if stream.take(32).read_to_string(&mut word).is_ok() && !word.is_empty() {
                heard(word);
            }
        }
    });
    Ok(())
}

/// Takes the socket away, so that the next command starts a new window.
pub fn hang_up() {
    if let Some(path) = path() {
        let _ = fs::remove_file(path);
    }
}
