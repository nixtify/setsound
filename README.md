<p align="center"><img src="data/io.github.nixtify.setsound.svg" width="96" alt=""></p>
<h1 align="center">setsound</h1>
<p align="center">Quick sound settings that pop up on a shortcut.</p>

A floating panel for Wayland. It sets the volume of your speakers, your microphone and every app, and the device each app
uses. It works with PipeWire and PulseAudio, and follows the colors, corners and font of
[Noctalia](https://github.com/noctalia-dev/noctalia) if you use it.

- **Real names and logos.** `cpal-pulseaudio-9938` is shown as the app it belongs to, and a Windows game under Proton
  gets the name and icon of the game.
- **One row per app**, however many sounds it plays. Apps you never want to see can be hidden.
- **Two layouts**: two columns, or a mixer with upright sliders.
- **Up to 150%** if you allow it.
- **Mute means mute.** Moving a slider never ends it, only the button does.
- **A player beside it** for music and videos, with a spinning record, a disc or the plain cover. If several apps play,
  one is large and the others wait below it. A click swaps them.

## Install

With [Nix](https://nixos.org/download/):

```bash
nix profile add github:nixtify/setsound
```

Update it later with:

```bash
nix profile upgrade setsound
setsound --quit
```

The second command ends the old version. The next press of the shortcut starts the new one.

To try it without installing:

```bash
nix run github:nixtify/setsound
```

<details>
<summary>NixOS or Home Manager configuration</summary>

```nix
{
  inputs.setsound = {
    url = "github:nixtify/setsound";
    inputs.nixpkgs.follows = "nixpkgs"; # share packages with the rest of the system
  };
}
```

Import `inputs.setsound.nixosModules.default` or `inputs.setsound.homeModules.default`, then:

```nix
programs.setsound.enable = true;
```

</details>

For other distributions, see [Build from source](#build-from-source).

## Shortcut

Bind `setsound` to a key. It opens the panel, and closes it if it is open.

**Hyprland**, in `~/.config/hypr/hyprland.lua`:

```lua
hl.bind("SUPER + S", hl.dsp.exec_cmd("setsound"))
```

Versions that still use `hyprland.conf` want `bind = SUPER, S, exec, setsound` there.

**Mango**, in `~/.config/mango/config.conf`:

```ini
bind=SUPER,s,spawn,setsound
```

**Niri**, in the `binds` section of `~/.config/niri/config.kdl`:

```kdl
Mod+S { spawn "setsound"; }
```

**Umbriel**, below `[keybinds]` in `~/.config/umbriel/config.toml`:

```toml
"Mod+S" = { action = "spawn setsound", repeat = false }
```

## Always ready

Start setsound once. From then on it starts with your desktop and waits, so that the shortcut opens it at once. It does
this with a systemd service of your user, which "Keep ready" in the settings adds and removes.

This needs a desktop that starts `graphical-session.target`. Umbriel and Niri do when they are started as a session. With
others, such as Mango, add this command to what starts with your desktop. For Mango:

```ini
exec-once=setsound --background
```

Switch "Keep ready" off before you uninstall setsound, so that the service goes as well.

## Keys

| Key | |
|---|---|
| `Tab` | Next control |
| Arrows, mouse wheel | Change the volume |
| `Page Up`, `Page Down` | Change it in larger steps |
| `Home`, `End` | 0% and 100% |
| `M` | Mute or unmute |
| `Space` | Play or pause |
| `Ctrl` `,` | Settings |
| `Esc` | Back, or close |

In a list that is too long for the window, the mouse wheel scrolls instead.

## Player

It appears by itself as soon as an app that supports MPRIS plays something, which nearly all browsers and music players
do. The settings put it on the left, on the right or away, and choose how it looks:

- **Cover:** a record that turns with the cover in its middle, a disc, or the plain cover with round or square corners.
- **Progress:** a wave, a bar or dots. Drag it to jump.
- **Center:** the sound alone in the middle of the monitor, or both panels together.

Covers from the web are loaded from the address that the app gives, and are not stored.

## Settings

The gear opens them. They are kept in `~/.config/setsound/config.toml`. To hide an app, point at it and click the
crossed-out eye. The settings bring it back.

## Build from source

You need Rust 1.93 or newer, GTK 4.14 or newer, gtk4-layer-shell and libpulse.

**Debian 13, Ubuntu 25.04 or newer.** Their Rust can be too old, so it comes from [rustup](https://rustup.rs):

```bash
sudo apt install build-essential curl git pkg-config libgtk-4-dev libgtk4-layer-shell-dev libpulse-dev
```

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

**Arch Linux:**

```bash
sudo pacman -S --needed base-devel git rust gtk4 gtk4-layer-shell libpulse
```

Then, in a new terminal:

```bash
git clone https://github.com/nixtify/setsound && cd setsound
```

```bash
cargo build --release --locked
```

```bash
sudo install -Dm755 target/release/setsound -t /usr/local/bin
```

```bash
sudo install -Dm755 target/release/setsound-panel -t /usr/local/libexec
```

```bash
sudo install -Dm644 data/io.github.nixtify.setsound.svg -t /usr/local/share/icons/hicolor/scalable/apps
```

```bash
sudo install -Dm644 data/io.github.nixtify.setsound.desktop -t /usr/local/share/applications
```

**Nix**, for working on it:

```bash
nix develop
```

## License

[GPL-3.0-or-later](LICENSE)
