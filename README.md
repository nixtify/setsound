<p align="center"><img src="data/io.github.nixtify.setsound.svg" width="96" alt=""></p>
<h1 align="center">setsound</h1>
<p align="center">Quick sound settings that pop up on a shortcut.</p>

A floating panel for Wayland that sets the volume of your speakers, your microphone and every app, and the device each
app uses. It works with PipeWire and PulseAudio, and takes its colors, corners and font from
[Noctalia](https://github.com/noctalia-dev/noctalia) if you use it.

- **Real names and logos.** `cpal-pulseaudio-9938` is shown as the app it belongs to, and a Windows game under Proton
  gets the name and icon of the game.
- **One row per app**, however many sounds it plays.
- **Hide apps** you never want to see, such as the shell with its notification sounds.
- **Two layouts**: two columns, or a mixer with upright sliders.
- **Up to 150%** if you allow it.

## Install

```bash
nix profile add github:nixtify/setsound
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

With Home Manager, `programs.setsound.autostart = true;` gets it ready when you log in.

</details>

## Shortcut

Bind `setsound` to a key. It opens the panel, and closes it if it is open.

| Compositor | Line |
|---|---|
| Hyprland | `bind = SUPER, S, exec, setsound` |
| Mango | `bind=SUPER,s,spawn,setsound` |
| Niri | `Mod+S { spawn "setsound"; }` |
| Umbriel | `"Mod+S" = { action = "spawn setsound", repeat = false }` below `[keybinds]` |

After the first press it waits in the background, so that it opens at once. Start `setsound --background` when you log
in to have the first press just as fast, or switch off "Keep ready" in the settings if nothing should wait.

## Keys

| Key | |
|---|---|
| `Tab` | Next control |
| Arrows, mouse wheel | Change the volume |
| `Page Up`, `Page Down` | Change it in larger steps |
| `Home`, `End` | 0% and 100% |
| `M` | Mute |
| `Ctrl` `,` | Settings |
| `Esc` | Back, or close |

## Settings

The gear opens them. They are kept in `~/.config/setsound/config.toml`. To hide an app, point at it and click the
crossed-out eye. The settings bring it back.

## License

[MIT](LICENSE)
