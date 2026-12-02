<p align="center">
  <img src="docs/header.jpg" alt="Aether" width="100%">
</p>

<p align="center">
  <img src="docs/logo.png" alt="Aether logo" width="96"><br>
  <b>Linux rices on Windows, yeah</b><br>
  Real Quickshell desktop shells plus a Hyprland-style tiling window manager, running natively on Windows.
</p>

<p align="center">
  <a href="https://github.com/crszy/aether/releases/latest"><img src="https://img.shields.io/github/v/release/crszy/aether?label=download&color=8b7cf6" alt="Download"></a>
  <a href="https://discord.gg/hGdR8GHPEM"><img src="https://img.shields.io/badge/Discord-join-5865F2?logo=discord&logoColor=white" alt="Discord"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?logo=windows&logoColor=white" alt="Windows 10/11">
</p>

---

## Windows desktop fork

The `windows-desktop` branch builds on Aether v2.2.0. Build the branch from source for these changes. The installation links below point to upstream releases.

- Right-click a Caelestia launcher result or press **Shift+Enter** to open its action menu. Use the arrow keys to move through the menu and **Escape** to return to search.
- Use **Ctrl+Shift+Enter** to run a supported app as administrator, **Ctrl+Shift+C** to copy the result, **Ctrl+Shift+E** to open its location, or **Ctrl+Shift+R** to open its folder in Terminal. **Ctrl+Shift+Delete** opens Windows installation settings for supported apps.
- In **Panels → Launcher → Opening apps**, set separate Enter/click defaults for closed, multi-window and single-instance apps. The action menu is explicit: **Open** lets the app decide; **Open here** requests the current workspace, bringing a verified single window to you; **Go to existing** visits it in place. [Supported apps, refusal cases and checks](tests/launcher-workspace/OPEN.md).
- Caelestia requests exclusive keyboard focus while its launcher is open.
- To keep the native Windows taskbar hidden, open `>aether`. Enable **Hide the Windows taskbar** and turn off **Reveal the Windows taskbar at the screen edge**. The native taskbar returns when Aether quits.
- [Match Windows backgrounds to Aether](docs/windows-background-sync.md) to save stills for the desktop and Windows lock screen before the live shell starts.

## Install

1. Download **AetherSetup.exe** from the [latest release](https://github.com/crszy/aether/releases/latest)
   (or `Aether-portable.zip` if you don't want an installer).
2. Run it. Everything Aether replaces is backed up, and uninstalling puts it back.
3. Open the launcher (`Super`, then type) and type `>aether` for Settings.

Questions, rices to share, bugs: **[join the Discord](https://discord.gg/hGdR8GHPEM)**.

## Showcase

<!-- Clips go in docs/media/ (GIF or MP4, recorded on a neutral wallpaper). -->

| Shells | AetherWM tiling |
| --- | --- |
| *Caelestia, end-4, DMS, Noctalia, Ryoku and Zenith, mixed and matched* | *Open at the mouse, Hyprland-style open/close/move animations* |

## What you get

- **Real Linux shells.** Caelestia (Aether's own shell), end-4's illogical-impulse, DankMaterialShell, Noctalia, Ryoku
  and Zenith: their bars, docks, launchers, lock screens, OSDs, notifications and desktop widgets, ported to Windows.
- **Mix & match.** Take each part from a different shell: a DMS bar, a Noctalia dock, a Caelestia launcher, a Ryoku
  lock screen...
- **AetherWM.** Tiling that reads Hyprland's own config (`~/.config/hypr/hyprland.conf`): keybinds, gaps, borders,
  workspaces, window rules and animations (`windowsIn`, `windowsOut`, `windowsMove`, popin/slide/fade/genie). New
  windows open where your mouse is. There is also a niri-style scrolling mode (`aetherwm mode niri`).
- **AetherStore.** Paste any Linux dotfiles repo and Aether picks out what works on Windows: Hyprland configs,
  kitty/foot/Alacritty themes as Windows Terminal profiles, fastfetch, Starship, Zen/Firefox themes, Hyprlock lock
  screens, wallpapers and whole Quickshell shells.
- **One settings center.** `>aether` opens Aether Settings from any shell.
- **Your own pieces.** Drop a QML file into `~/.config/caelestia/user` and it becomes a widget, panel, lock screen,
  dashboard tab or mod, reloaded live. Any `~/.config/quickshell/<name>` config runs like `qs -c <name>` on Linux.

## AetherWM from a terminal

```
aetherwm status
aetherwm start --hyprland      # or --niri, --infinitedesk
aetherwm reload                # after editing hyprland.conf
aetherwm stop
```

### Workspace appearance on Windows

[Assign stills and accents to groups of AetherWM workspaces](docs/windows-workspace-appearance.md), optionally per display. This is opt-in and does not change Windows wallpaper or export application themes.

### On-demand numbered workspaces

Opt in with `general:dynamic_numbered_workspaces = true` in `hyprland.conf`, then run `aetherwm reload`.
Unbound **Alt+1–9** and **Alt+0** select workspaces 1–10 on the selected monitor (0 selects 10).
Explicit bindings and `--hyprland-alt` aliases take precedence. The generated bindings are for the
top-row digits in the default submap, not the numeric keypad or other submaps.

Opt-in is refused if a connected or cached display, or a workspace matching rule, already uses
routes beyond ten slots per monitor. Reload then leaves the running configuration and legacy routes
unchanged. Startup logs the refusal and uses the explicit legacy configuration. Resolve the legacy
routes before enabling; no windows are moved or renumbered by the opt-in check.

If the window manager is paused, reload and runtime config keywords are refused. Unpause and retry.
`aetherwm reload` and `hyprctl reload` report the server's `ok` or `error: …` reply; the current CLI
exit status alone does not distinguish a server refusal from an accepted reload. Runtime layout and
gap keywords build on the last accepted configuration; reload is what picks up file edits.

An inactive workspace disappears from Hypr IPC and the native overview when its last window leaves.
Named, configured and explicitly ensured workspaces stay available. Numbers do not shift when another
workspace disappears; monitor 2 still uses IPC IDs 11–20. This is separate from niri's trailing empty workspace.
Legacy Komorebi state and cycling still use dense numeric slots; their empty positions are not overview
cards or Hypr IPC workspaces. The temporary app launcher can reuse an unclaimed empty slot without
shifting numbers or reusing the previous workspace. Canvas stays hidden if it cannot select an
available numbered workspace. Moving an entire workspace between monitors is unavailable because the
legacy move would shift its neighbors; moving individual windows still works.

### Workspace layout defaults by physical display

In Hyprland mode, run `aetherwmc monitor-information` to find `serial_number_id` and `device_id`.
Use the exact identifier in `hyprland.conf` (or a `.conf` sourced from it), then run `aetherwm reload`:

```ini
aether {
    display_layout {
        serial:EXAMPLE:PORTRAIT:01 = rows
        device:EXAMPLE-LANDSCAPE-DEVICE-INSTANCE = scrolling
    }
}
```

`rows` tiles windows above and below each other; `scrolling` uses horizontally scrolling columns.
This does not change where apps open, workspace navigation, or the on-demand numbering setting.
Leave a display out to keep its usual layout behavior.

Prefer a populated, unique serial; preserve it exactly, including colons and case. If the serial
is missing, unusable, or duplicated, use the full `device_id` (ASCII case-insensitive). That is a
Windows device instance ID and can change with a port, adapter, or dock. Do not use `DISPLAY1`, a
model name, orientation, or a workspace number. Use only one selector per display unless both
aliases intentionally choose the same layout. A selector matching no display or multiple displays
has no effect; conflicting uniquely matched aliases leave that display without a scoped default.
Malformed declarations, unclosed display-layout blocks, and repeated selectors (including repeats
in sourced files) refuse reload without replacing the last accepted config. Check the server's `ok` / `error:` reply, not just
the CLI exit code.

The default applies to existing and newly created workspaces that inherit their layout. An
explicit workspace layout remains in force for that live workspace across reload and ordinary
reconnect. A numbered workspace that retires and is recreated inherits again. Manual choices
are not guaranteed to survive a WM restart. Removing a display's rule restores inherited
workspaces to their ordinary layout; an explicit choice is not reset by removing the rule.

## In this repo

| Folder | What it is |
| --- | --- |
| `shell/` | Aether's Quickshell config: Caelestia for Windows, the ported shells, Aether Settings, the store engine |
| `engine/` | The Windows build of Quickshell that runs it all (fork of quickshell-windows) |
| `aetherwm/` | AetherWM, the tiling window manager (Rust) |
| `launcher/` | Starts, syncs and watches the shell |
| `cli/` | The command-line tool |
| `ryoku/` | The Ryoku port |
| `ports/` | Scripts and overrides that port each Linux shell |
| `store/` | AetherStore lists and previews |
| `installer/` | The installer |
| `tools/` | Small helpers |

Building needs Visual Studio 2022 (C++), Qt 6, Rust (GNU toolchain) and Go; the scripts in `ports/`, `installer/`
and `engine/` show the steps.

## Credits

Aether stands on these projects, go support them:
[Quickshell](https://github.com/outfoxxed/quickshell) ·
[quickshell-windows](https://github.com/nunreasonable/quickshell-windows) ·
[Caelestia](https://github.com/caelestia-dots/shell) ·
[end-4 / dots-hyprland](https://github.com/end-4/dots-hyprland) ·
[DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell) ·
[Noctalia](https://github.com/noctalia-dev/noctalia-shell) ·
[Ryoku](https://github.com/Ryoku-dev/ryoku) ·
[Zenith](https://github.com/zaeemali272/zenith-shell) ·
[Hyprland](https://github.com/hyprwm/Hyprland) ·
[komorebi](https://github.com/LGUG2Z/komorebi) by LGUG2Z, which AetherWM began as a fork of
(via [cipheroute's fork](https://github.com/cipheroute/komorebi)).

Licences: see [THIRD-PARTY.md](THIRD-PARTY.md).

## Licence

AGPL-3.0-or-later (`LICENSE`; the GPL-3.0 text it builds on is kept as `LICENSE-GPL-3.0`), except `aetherwm/` (Komorebi License 2.0.0, personal non-commercial use, see
`aetherwm/LICENSE.md`), `engine/` (LGPL-3.0, like Quickshell), and ported code, which keeps its own licence (DMS and
Noctalia MIT, DarkShadowShell MIT, serpantinum AGPL-3.0, Zenith public domain, `tools/m3shapes` Apache-2.0).

The old native ImGui Aether (v1.x) is on the [`native-v1`](https://github.com/crszy/aether/tree/native-v1) branch.
