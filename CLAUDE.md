# setsound

Quick sound settings that pop up on a shortcut. Rust, GTK 4, libpulse.

## Layout

There are two programs. `setsound` (`src/main.rs`) is what the shortcut starts. It must stay free of GTK, because loading
that takes longer than everything else. It wakes `setsound-panel` (`src/panel.rs`) through a socket, or becomes it.

- `src/signal.rs`, `src/listener.rs`: the socket and the words on it.
- `src/server.rs`: the connection to PipeWire or PulseAudio, on the main loop of the window. Nothing in it waits.
- `src/sound.rs`: devices and streams as the interface sees them, and short names for devices.
- `src/groups.rs`: merges the sounds of an app into one row and leaves out hidden apps.
- `src/who/`: finds out which app a sound belongs to. Read the top of `mod.rs` before you change the order of the clues.
- `src/ui/`: the window. `mod.rs` holds the state, `window.rs` builds both window modes and the movement, `board.rs` both
  layouts, `channel.rs` one device or app, `fader.rs` and `mute.rs` draw themselves, `motion.rs` has the springs,
  `style.rs` writes the CSS.
- `src/theme.rs`: colors and shape from Noctalia.
- `src/config.rs`: settings in `~/.config/setsound/config.toml`.
- `nix/`, `data/`: packages.

## Rules

- Sizes and colors come from `style.rs`, `px()`, `look()` and the theme. No fixed values elsewhere.
- The scale is always one at which text has whole pixels, and the window grows with it. Bars that stand still lie on whole
  pixels too.
- Text is drawn without hinting (`whole_letters`). Without that, GTK cuts letters off at the top.
- Slow work, such as looking for names and logos, runs in `background`, never in the thread of the window.
- Channels are updated and not made again, so that a slider in somebody's hand and an open list survive.
- Movement answers to what the person does. Nothing moves by itself, and a window that stands still draws nothing.
- Never show a technical name if there is any better one. Long names are shortened and never move anything.
- The window stays usable at half and a third of a monitor.
- Interface texts are short and plain English.

## Commands

```bash
nix develop
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
nix flake check
```
