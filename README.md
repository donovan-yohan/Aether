# Aether for Windows · Donovan Yohan’s fork

[crszy’s Aether](https://github.com/crszy/Aether) brings Quickshell desktop shells and a Hyprland-style tiling window manager to Windows 10 and 11.

I changed how Aether handles multiple monitors. If the Greenshot editor is open on another screen, for example, I can use the launcher to go to that window or bring it to my current workspace.

**For my changes, [build from `main`](#build-this-fork).** `windows-desktop` is a separate branch. The [upstream installer](#install-upstream-aether) installs crszy’s version, not this fork.

![Opening apps settings: Open here for closed and multi-window apps, Go to existing for single-instance apps](docs/launcher-opening.png)

*Aether Settings → Panels → Launcher. This is the fork’s [Opening apps panel](shell/modules/aethersettings/LauncherOpenSection.qml), rendered in Qt with the default choices.*

## What I changed

- **Launcher placement.** Press and release the Windows key (**Super**) to open the Caelestia launcher on the display under the pointer, even if another display has keyboard focus. The window switcher stays on the display where it opened.
- **App actions.** Right-click a launcher result or press **Shift+Enter**. For supported apps, **Open here** requests a new window on the current workspace or brings a verified single-instance window to you. **Go to existing** focuses the window where it is without launching another process. **Open** leaves placement to Windows or the app.
- **Workspace layouts.** Use [rows on a portrait display and scrolling columns on a wide display](#workspace-layout-defaults-by-physical-display). You can also [create numbered workspaces on demand](#on-demand-numbered-workspaces) without renumbering the others when one empties.
- **Backgrounds.** [Set wallpaper and accents by workspace group](docs/windows-workspace-appearance.md) without changing Windows. Separately, you can [sync stills to the Windows desktop or set the lock screen picture](docs/windows-background-sync.md).

## Build this fork

Use `shell/`, `engine/`, and `aetherwm/` from the same `main` revision. Copying the QML alone into an upstream installation won’t add the Windows engine or window manager changes.

The build scripts assume a local development setup. **Check the paths before running them.** [Staging](installer/stage-aether.ps1) clears its output directory and copies an existing shell installation. [Installer packaging](installer/make-installer.ps1) expects that directory and other local files. Neither script builds the whole fork from a fresh clone.

- **Windows Quickshell engine:** [Set up the cross-compiler](engine/windows/toolchain.sh), then [build the engine](engine/windows/build.sh). The scripts use a Linux host, Qt 6, Clang, CMake, Ninja, and xwin.
- **Launcher and shell ports:** The [launcher](launcher/build.bat) and [Caelestia plugin](ports/build-caelestia-win.bat) scripts expect Visual Studio 2022 with C++ and Qt 6.11.2. The [Ryoku tools](ports/ryoku-go-build.sh) use Go.
- **AetherWM:** In a Windows development shell with Rust and the MSVC C++ tools, run `cargo build --locked -p komorebi -p komorebic` from [aetherwm/](aetherwm/). The [installer script](installer/build-aether-tiling.ps1) copies packaged binaries if available. Its `-FromSource` path uses Rust’s GNU toolchain and expects `gnu-as` and the source beside the script. See the [Komorebi licence](aetherwm/LICENSE.md) and [permission granted to upstream](aetherwm/PERMISSION.md) before distributing binaries.

## Install upstream Aether

1. Download `AetherSetup.exe` from [crszy’s latest release](https://github.com/crszy/Aether/releases/latest), or choose `Aether-portable.zip` for a portable copy.
2. Run the installer or extract the portable archive and start Aether.
3. Press **Super** and type `>aether` to open Aether Settings.

See the [getting started guide](docs/GETTING-STARTED.md) and the [upstream project](https://github.com/crszy/Aether) for setup and release support.

## Configure this fork

### Caelestia launcher and Windows taskbar

Type `>aether` in the launcher to open Aether Settings. Choose **Mix & match → Launcher → Caelestia**. The launcher requests exclusive keyboard focus when open outside fullscreen mode.

Under **Panels → Launcher → Opening apps**, set separate defaults for closed, multi-window, and single-instance apps. **Enter** or a click uses the default unless you’ve set the app to use a temporary workspace. See [supported apps and placement limits](tests/launcher-workspace/OPEN.md).

Use the arrow keys to navigate the action menu and **Escape** to return to search. These shortcuts depend on the selected result.

| Shortcut | Action |
| --- | --- |
| **Ctrl+Shift+Enter** | Run as administrator |
| **Ctrl+Shift+C** | Copy the result |
| **Ctrl+Shift+E** | Open the file location |
| **Ctrl+Shift+R** | Open the folder in Windows Terminal |
| **Ctrl+Shift+Delete** | Manage the app’s installation in Windows Settings |

To keep the native taskbar hidden, enable **Hide the Windows taskbar** and turn off **Reveal the Windows taskbar at the screen edge** where available. The taskbar returns when Aether quits.

### AetherWM from a terminal

```powershell
aetherwm status
aetherwm start --hyprland      # or --niri, --infinitedesk
aetherwm reload                # after editing hyprland.conf
aetherwm stop
```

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
        device:EXAMPLE-LANDSCAPE-DEVICE-INSTANCE = scrolling, 3
    }
}
```

`rows` tiles windows above and below each other. `scrolling, 3` requests three visible columns.
Use `scrolling` without a count to keep the default column count. To change the count for the focused
workspace, run [`aetherwmc scrolling-layout-columns 2`](aetherwm/docs/cli/scrolling-layout-columns.md).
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

## What comes from upstream

Aether lets you combine parts of Caelestia, end-4’s illogical-impulse, DankMaterialShell, Noctalia, Ryoku, and Zenith. For example, you can use a DMS bar, a Noctalia dock, and the Caelestia launcher together.

- **AetherWM** reads keybindings, gaps, borders, workspace rules, and animations from `~/.config/hypr/hyprland.conf`. Use `aetherwm mode niri` for a scrolling layout.
- **AetherStore** imports compatible parts of Linux dotfiles, including terminal themes, Hyprland configs, wallpapers, and Quickshell shells.
- **Custom QML** goes in `~/.config/caelestia/user` for live reloading of widgets, panels, lock screens, dashboard tabs, and mods. Run a config from `~/.config/quickshell/<name>` with `qs -c <name>`.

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

## Credits

The original [Aether project by crszy](https://github.com/crszy/Aether) builds on these projects.

[Quickshell](https://github.com/outfoxxed/quickshell) ·
[quickshell-windows](https://github.com/nunreasonable/quickshell-windows) ·
[Caelestia](https://github.com/caelestia-dots/shell) ·
[end-4 / dots-hyprland](https://github.com/end-4/dots-hyprland) ·
[DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell) ·
[Noctalia](https://github.com/noctalia-dev/noctalia-shell) ·
[Ryoku](https://github.com/Ryoku-dev/ryoku) ·
[Zenith](https://github.com/zaeemali272/zenith-shell) ·
[Hyprland](https://github.com/hyprwm/Hyprland) ·
[Kando](https://github.com/kando-menu/kando) (radial menu design and format) ·
[komorebi](https://github.com/LGUG2Z/komorebi) by LGUG2Z. AetherWM began as a fork of [cipheroute’s komorebi fork](https://github.com/cipheroute/komorebi).

Licences: see [THIRD-PARTY.md](THIRD-PARTY.md).

## Licence

AGPL-3.0-or-later (`LICENSE`; the GPL-3.0 text it builds on is kept as `LICENSE-GPL-3.0`), except `aetherwm/` (Komorebi License 2.0.0, personal non-commercial use, see
[aetherwm/LICENSE.md](aetherwm/LICENSE.md)), `engine/` (LGPL-3.0, like Quickshell), and ported code, which keeps its own licence (DMS and
Noctalia MIT, DarkShadowShell MIT, serpantinum AGPL-3.0, Zenith public domain, `tools/m3shapes` Apache-2.0).

The old native ImGui Aether (v1.x) is on the [`native-v1`](https://github.com/crszy/Aether/tree/native-v1) branch.
