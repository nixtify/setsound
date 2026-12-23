//! Which windows are open. Wayland itself does not tell which process a window belongs to, but the desktops do.

use std::{
    env,
    io::Write,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;
use serde_json::Value;

/// A desktop that is busy must not keep the names of apps waiting.
const PATIENCE: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub process: u32,
    pub app_id: String,
    pub title: String,
}

/// The windows of Umbriel, Mango, Niri or Hyprland. Empty on other desktops.
pub fn open() -> Vec<Window> {
    let answer = umbriel().or_else(mango).or_else(niri).or_else(hyprland);
    answer.map(|(list, id)| windows(&list, id)).unwrap_or_default()
}

/// The list of windows, and what that desktop calls the ID of an app.
type Answer = (Value, &'static str);

fn umbriel() -> Option<Answer> {
    let socket = env::var_os("UMBRIEL_SOCKET").map(PathBuf::from).or_else(|| {
        let display = env::var("WAYLAND_DISPLAY").ok()?;
        Some(runtime()?.join(format!("umbriel-{display}.sock"))).filter(|socket| socket.exists())
    })?;
    Some((ask(&socket, "{\"cmd\":\"windows\"}\n")?.get_mut("ok")?.take(), "app_id"))
}

fn mango() -> Option<Answer> {
    let socket = PathBuf::from(env::var_os("MANGO_INSTANCE_SIGNATURE")?);
    Some((ask(&socket, "get all-clients\n")?.get_mut("clients")?.take(), "appid"))
}

fn niri() -> Option<Answer> {
    let socket = PathBuf::from(env::var_os("NIRI_SOCKET")?);
    Some((ask(&socket, "\"Windows\"\n")?.get_mut("Ok")?.get_mut("Windows")?.take(), "app_id"))
}

fn hyprland() -> Option<Answer> {
    let instance = env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    Some((ask(&runtime()?.join("hypr").join(instance).join(".socket.sock"), "j/clients")?, "class"))
}

fn runtime() -> Option<PathBuf> {
    env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
}

/// All of them take one request and answer with one piece of JSON.
fn ask(socket: &Path, request: &str) -> Option<Value> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(PATIENCE)).ok()?;
    stream.set_write_timeout(Some(PATIENCE)).ok()?;
    stream.write_all(request.as_bytes()).ok()?;
    // Stops at the end of the answer and does not wait for the connection to close.
    Value::deserialize(&mut serde_json::Deserializer::from_reader(stream)).ok()
}

fn windows(list: &Value, id: &str) -> Vec<Window> {
    let text = |window: &Value, key: &str| window[key].as_str().unwrap_or_default().to_string();
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|window| {
            let process = window["pid"].as_u64().and_then(|process| u32::try_from(process).ok())?;
            Some(Window { process, app_id: text(window, id), title: text(window, "title") })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn windows_without_a_process_are_left_out() {
        let list = json!([
            {"pid": 12, "app_id": "a.b", "title": "One"},
            {"pid": -1, "app_id": "x"},
            {"pid": null, "app_id": "y"},
            {"pid": 13, "app_id": null},
        ]);
        let found = windows(&list, "app_id");
        assert_eq!(found.iter().map(|window| window.process).collect::<Vec<_>>(), [12, 13]);
        assert_eq!((found[0].app_id.as_str(), found[1].app_id.as_str()), ("a.b", ""));
    }
}
