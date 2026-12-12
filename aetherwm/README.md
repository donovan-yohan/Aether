# komorebi fork: Hyprland-like animations

> **As is.** I made this for myself and publish the source the way it is on my machine.
> It was only ever tested on one PC (Windows 11, two monitors, my apps). There is no
> support and I won't fix things for other setups. You can change it yourself, or hand
> [AGENTS.md](./AGENTS.md) to an AI coding agent and let it build and set it up for you.

Based on komorebi **v0.1.41**. All changes live on the `first-simple` branch.

[![demo](./media/preview.webp)](./media/demo.mp4)

*Click the preview for the full video (48 s, 1080p, 120 fps, AV1).*

## Hyprland mode (Aether)

`komorebi --hyprland` (Aether: Settings > Hyprland > "Hyprland window manager") turns this fork into Hyprland
for Windows. Plan and status: [HYPRLAND-PLAN.md](./HYPRLAND-PLAN.md).

- **Config**: `~/.config/hypr/hyprland.conf` in Hyprland's syntax, or `hyprland.lua` (through Aether's
  `hyprlua.exe`). `$variables`, `source =`, sections, every `bind*` flag, submaps, `exec(-once)`, `env`.
- **Keys**: handled by komorebi itself (no whkd). `--hyprland-alt`: every SUPER bind also works with ALT
  (Windows keeps SUPER+L for locking). `bindm` drags move/resize windows.
- **Dispatchers**: exec, killactive, togglefloating, fullscreen 0/1, movefocus, movewindow, swapwindow,
  resizeactive, workspace / movetoworkspace(silent) (ids 1-10 first monitor, 11-20 second, ...),
  togglespecialworkspace, focusmonitor, togglesplit, layoutmsg, cyclenext, exit, and the extras
  `toggledesktop` (all-monitor desktop reveal; see below),
  `overview`, `setlayout`, and the infinite canvas: `movetocanvas` pushes the active window onto InfiniteDesk's
  canvas, `canvas` goes there (an empty workspace, InfiniteDesk's pan/zoom keys live) and back; `movetoworkspace N` returns it.
- **Layouts**: dwindle (Hyprland's split rule on the BSP layout; togglesplit flips one split, resizeactive
  moves exact pixels), master (orientation, mfact), scrolling on any number of monitors.
- **Rules**: windowrule / windowrulev2 (float, tile, workspace, monitor, size, move, center, fullscreen,
  maximize), workspace rules (gapsin, gapsout, defaultName, on-created-empty).
- **IPC**: Hyprland's sockets as named pipes at `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/` -
  `hyprctl` (j/clients, workspaces, monitors, activewindow, dispatch, keyword, getoption, binds, reload...)
  and the event socket, so shells written for Hyprland follow it.
- **Looks**: `animations {}` onto this fork's animations (workspaces: slide / slidevert / fade / slidefade,
  windows; Hyprland's beziers), decoration:rounding as Windows 11 corners, inactive_opacity.
- Not on Windows / not done: gradient borders (first colour), blur and shadows (Windows draws them),
  pseudotile, pin, several masters.

### Choose how many scrolling columns fit

Run `aetherwmc monitor-information` and replace the example IDs with the exact
`serial_number_id` or full `device_id` of each display. In `hyprland.conf`, edit
any existing rule for that display rather than adding a second one. Then run
`hyprctl reload`.

```ini
aether:display_layout:serial:WIDE-SERIAL = scrolling, 3
aether:display_layout:device:TABLET-DEVICE-ID = scrolling, 2

# Optional. Pick an unused chord.
bind = ALT CTRL, C, scrollingcolumns, next
```

`hyprctl dispatch scrollingcolumns 3` or `aetherwmc scrolling-layout-columns 3`
sets the focused workspace only. This choice takes precedence over column rules
and display defaults for the life of that workspace. It leaves other layout
settings alone. `next` cycles 2 → 3 → 4 → 2. With five automatic
tiles at three columns, focusing C, D, then E shows ABC, BCD, then CDE.
A manually sized column keeps its width. Plain `scrolling` keeps the existing
width default. The minimum column width is 96 pixels when space permits.

### Move a window from the overview

Open your existing `overview` binding (or run `hyprctl dispatch overview` in Hyprland mode).
Drag a live window thumbnail onto a different workspace card. The card highlights as a drop
target; releasing over it closes the overview and sends the grabbed window without switching to
that workspace. You can still visit it normally or activate the moved window later. Drop onto an
inactive workspace card; an already-visible workspace, the original card, or the empty canvas is
not a target. Click still enters a workspace, dragging the background still pans, the wheel still
zooms, and Escape closes the overview.

This route moves ordinary unlocked, single-window tiles. It does not split stacks or move
floating or fullscreen windows. Launcher reservations, special workspaces, and displays currently
in a workspace transition are excluded. For live previews of background windows, keep Aether's
Park workspace-hiding behavior.

The interaction follows [end-4's July 2025 Quickshell overview](https://github.com/end-4/dots-hyprland/blob/e06ab94fb6f52969aef484ae6501af1178e7ec8a/.config/quickshell/modules/overview/OverviewWidget.qml#L212-L219):
preview while dragging, then send the exact grabbed window on release. Aether uses its existing
Windows DWM overview and does not require a Quickshell change or additional capture loop.

### Configure overview motion

The native overview has its own animation in `hyprland.conf`. For example:

```ini
animations {
    bezier = overviewSpring, 0.42, 1.67, 0.21, 0.90
    animation = overview, 1, 3.5, overviewSpring
}
```

Reload to apply it. The fields are enable (`0` or `1`), speed in deciseconds (`3.5` is 350 ms),
and a named Bézier curve. Enabled durations are limited to 10–1000 ms. The overview uses `global`
when no `overview` entry is set, or Caelestia's 350 ms fast spatial curve when neither is set.
`animations:enabled = false` and the Windows **Animation effects** setting also disable the zoom.
These settings apply to opening and normal closing. Dragged thumbnails track the pointer directly,
and accepted drops still dismiss immediately so a stale preview cannot be mistaken for the move.

### Edit a workspace layout from the overview

While the overview has keyboard focus, use an existing Hyprland layout binding over a workspace
card. The card under the pointer wins; move the pointer between cards to use the keyboard-selected
card (Left/Right, H/L, or A/D). An accent outline marks the card that changed. Editing keeps the
overview open without switching workspaces. An inactive card is reprojected without moving its
real windows.

Supported bindings are `setlayout` with a known layout, `layoutmsg orientation…` on a master
layout, and `togglesplit` (or `layoutmsg togglesplit`) on a supported Dwindle split. Dwindle edits
rotate one split, never mirror the whole layout. Cards that retired or aren't editable, and edits
that would conflict with a current layout rule, don't fall back to the underlying workspace.
Unsupported layout bindings are ignored while the overview owns the keyboard. Other bindings and
commands sent directly over IPC keep their usual behavior. No new keys are assigned by the overview.

### Open Floating

Add one reusable shortcut in Hyprland mode (choose an unused chord), then reload AetherWM:

```ini
bindd = SUPER SHIFT, O, Open Floating, openfloating
```

The shortcut opens a native Windows chooser for a local `.exe`, with no console window for the
chooser. Cancel closes it without opening an app. `hyprctl dispatch openfloating` opens the same
chooser; the dispatcher does not take a file path. There are no per-app settings.
The chooser and its native prompts are not tiled or added to a workspace. Windows still
decides foreground activation; if it opens behind another app, select the dialog normally.

Aether uses normal Windows Shell Open, including any Windows warnings. If the selected program
starts a direct new process and creates an eligible window on its normal monitor/workspace route,
Aether floats that first window without tiling or centering it. A conflicting rule for that window
still wins; unrelated rules don't block the action. If Windows reuses an existing window, a broker
launches the app, or Aether can't confirm placement, the chooser reports that without retrying.
The action does not force a monitor, resize existing windows, or suppress windows the app itself opens.

For scripting and diagnostics, `aetherwmc open-floating <full-exe-path>` accepts one executable
path without app arguments. `aetherwmc open-floating --choose` opens the same dialog from the CLI.

### Reveal the desktop on all monitors

`toggledesktop` is opt-in and requires `--hyprland` without `--niri`. Classic and Niri modes reject
this action, including direct `ToggleDesktop` commands. For example, in a personal `hyprland.conf`:

```ini
bindd = SUPER, D, Show desktop, toggledesktop
```

`hyprctl dispatch toggledesktop` uses the same grouped action. One press switches all populated ordinary
outputs to eligible empty workspaces without changing the focused monitor or touching outputs that were
already empty. It reuses an empty workspace or appends one inside the display's workspace-ID block.
If any populated output has no safe route, no output switches. The action hides only managed windows;
it does not retile, minimize, park, invoke Windows Show Desktop, or touch unmanaged overlays.

The next distinct press restores the exact live origins together, provided the visit is still active.
A press during visibility settlement is deferred, not treated as a held-key repeat. Workspace navigation,
app activation or click, ordinary physical typing or editing keys passed through to a visible app, window
admission, or changed monitor topology can invalidate the return. A later press starts from the current
workspaces. Modifier-only, repeated and synthetic keys are not typing evidence. IME, accessibility, and
other input that bypasses the keyboard hook are not covered by the typing rule.
Use a consuming non-repeating `bind`/`bindd` for Win+D; the fork supplies no default chord.

After the first successful reveal with `--hyprland`, a show notification from a window Aether already
manages does not switch monitors or workspaces. Aether reasserts the current placement if the window
shows from an inactive workspace. Native foreground activation (for example, Alt+Tab) can still enter
the window's workspace. First-time windows, minimize restoration, and Uncloak retain their own paths.

If a normal stop cannot show a still-owned desktop-hidden window, Aether logs that HWND, stays running,
and keeps the visibility inverse. A new Stop can retry; a destroyed or replaced target is not a failure.

## What it does

- **Workspace switches slide** (or fade) on an overlay of live DWM window thumbnails,
  with an optional CSS-style bezier (eg. a slight overshoot).
- **Window moves and resizes animate** the same way: stretched live thumbnails glide from
  the old layout to the new one, the real windows are placed once, underneath.
- **Acrylic/mica windows don't turn see-through** while moving: a blurred wallpaper patch
  is drawn behind each window, with optional per-application calibration.
- **Windows 11 shadows** fade out as an animation starts and back in as it ends.
- **Rounded focus border** drawn around the focused window during animations.
- **Rapid workspace switching**: superseded switches are skipped (the last workspace asked
  for always wins), subscribers such as status bars are told about the new workspace and the
  window about to be focused *before* the switch is carried out, and windows which grab focus
  back a moment after being switched away from don't pull you back to their workspace.
- **`komorebic session`**: reads `komorebic ...` lines from stdin in one long-running process,
  so a hotkey daemon doesn't start a new process (~100 ms each on some machines) per key press.
- **`close_at_app_start_rules`**: windows which open themselves when their application starts
  (eg. the Steam friends list) are closed before they are ever shown; opening them later
  works as usual.
- `komorebic debug-window <hwnd>` (hidden): prints the rule matching of a window.

Measured on my machine: ~1.2 ms of work per animation frame, 140+ fps during layout changes,
a workspace switch announced to the bar 10–35 ms after the key press.

## Configuration

New fields in `komorebi.json` (the published schema doesn't know them, the fork does):

```json
"animation": {
  "enabled": true,
  "duration": 180,
  "fps": 144,
  "style": "EaseOutCubic",
  "workspace": {
    "kind": "Slide",
    "duration": 350,
    "bezier": [0.05, 0.9, 0.1, 1.05],
    "backdrop_blur": true,
    "backdrop_blur_radius": 30,
    "shadow": true,
    "border": { "width": 3, "offset": -1, "radius": 8, "colour": "#FFFFFFFF" },
    "backdrop_profiles": [
      { "exe": "WindowsTerminal.exe", "gain": [1.447, 1.454, 1.49], "offset": [3.9, 3.4, -0.4] },
      { "exe": "Zed.exe", "gain": [0.922, 0.926, 0.939], "offset": [6.3, 6.8, 4.9] }
    ]
  },
  "windows": {
    "duration": 400,
    "bezier": [0.05, 0.9, 0.1, 1.05]
  }
},
"close_at_app_start_rules": [
  [
    { "kind": "Exe", "id": "steamwebhelper.exe", "matching_strategy": "Equals" },
    { "kind": "Class", "id": "SDL_app", "matching_strategy": "Equals" },
    { "kind": "Title", "id": "Friends List", "matching_strategy": "Equals" }
  ]
]
```

| Field | Meaning |
| --- | --- |
| `workspace.kind` | `Slide`, `SlideVertical`, `Fade`, `SlideFade`, `SlideFadeVertical` |
| `workspace.bezier`, `windows.bezier` | `[x1, y1, x2, y2]` like CSS `cubic-bezier`, overrides `style` |
| `workspace.backdrop_blur` | blurred wallpaper behind windows during animations (default `true`) |
| `workspace.backdrop_profiles` | per-app acrylic as `gain * blurred wallpaper + offset` per RGB channel. **The numbers above were measured on my machine with my themes**; without a profile an acrylic app may brighten/darken slightly when the overlay appears and goes |
| `workspace.shadow` | fade Windows 11 shadows instead of popping them (default `true`) |
| `workspace.border` | focus border during animations (default: none) |
| `windows` | window move/resize animations on the overlay (on when the section is present) |
| `close_at_app_start_rules` | windows closed when they appear within 40 s of their process starting |

## My configs

The komorebi, whkd and yasb configs from the demo are in [`dotfiles/`](./dotfiles).

## Optional extras (patches, not part of this repository's build)

In [`fork-patches/`](./fork-patches):

- `whkd-0.2.10-komorebic-session.patch` — whkd sends `komorebic ...` bindings to one
  `komorebic session` instead of starting a process per key press. Apply to
  [whkd](https://github.com/LGUG2Z/whkd) v0.2.10 and build it.
- `yasb-2.0.5-fast-workspace-switching.patch` — [yasb](https://github.com/amnweb/yasb)
  v2.0.5: the komorebi workspaces widget follows rapid switches, the active window widget
  shows the window komorebi is about to focus, the komorebi pipe is polled every 5 ms.
- `qt-css-engine-2a178cf-no-full-size-frame.patch` — the CSS transition engine yasb uses:
  no one-frame flash of the full size when a transition restarts.

I applied the yasb ones by recompiling the changed modules into yasb's `lib/library.zip`,
which is a hack; building yasb from source with the patches is the clean way.

## License

Same as upstream: [Komorebi License 2.0.0](./LICENSE.md). It allows distributing the
**source code** with changes for personal, non-commercial use only, so there are no binaries
here: build it yourself.

## Upstream

This is a fork of [komorebi](https://github.com/LGUG2Z/komorebi) by LGUG2Z. Its original
README is kept in [README-upstream.md](./README-upstream.md); for everything not described
above (installation, configuration, keybindings) see the
[komorebi documentation](https://lgug2z.github.io/komorebi/).
