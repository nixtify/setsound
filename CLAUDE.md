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
- `src/media.rs`: media players over MPRIS, also without waiting. `src/cover.rs`: loads covers and trusts nothing.
- `src/ui/`: the window. `mod.rs` holds the state, `window.rs` builds both window modes and the movement, `board.rs` both
  layouts, `channel.rs` one device or app, `fader.rs` and `mute.rs` draw themselves, `motion.rs` has the springs,
  `style.rs` writes the CSS. `player.rs` is the panel of the player, `record.rs` its cover, `progress.rs` its position
  and `art.rs` the pictures for them.
- `src/theme.rs`: colors and shape from Noctalia.
- `src/autostart.rs`: the systemd service that starts the program with the desktop.
- `src/config.rs`: settings in `~/.config/setsound/config.toml`.
- `nix/`, `data/`: packages.

## Rules

- Sizes and colors come from `style.rs`, `px()`, `look()` and the theme. No fixed values elsewhere.
- The scale is always one at which text has whole pixels. Bars that stand still lie on whole pixels too. The size of the
  window is a setting of its own and changes nothing about the size of text.
- Only the button and `M` mute and unmute. No slider, wheel or arrow key ever does.
- Only the lists of apps scroll. The devices stay in sight.
- Text is drawn without hinting (`whole_letters`). Without that, GTK cuts letters off at the top.
- Slow work, such as looking for names and logos, runs in `background`, never in the thread of the window.
- Channels are updated and not made again, so that a slider in somebody's hand and an open list survive.
- Movement answers to what the person does. Only the record and the wave move by themselves, and only while something
  plays in an open window. A window that stands still draws nothing.
- Players keep their order while the window is open. Only a click on a card changes it.
- Never show a technical name if there is any better one. Long names are shortened and never move anything.
- The window stays usable at half and a third of a monitor.
- Everything in the repository is short, plain English: interface, code, documents and commit messages. No personal data,
  and no other files for assistants than this one.

## Commands

```bash
nix develop
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
nix flake check
```
