# Launcher monitor targeting

The built-in Caelestia launcher resolves its drawer once per `Super` release or `drawers.toggle launcher`: close the existing open drawer first, otherwise use the physical display under the pointer. The Windows engine resolves a physical screen point to an exact live `ShellScreen`; a known screen without a mounted drawer does not redirect to another screen. If the engine cannot resolve a screen, the existing focused-display fallback remains. The selected drawer's own fullscreen guard decides whether to open. `drawers.isOpen launcher` reports the same owner.

This is launcher intent, not a change to Windows hover activation or AetherWM workspace focus. Moving the pointer does not activate or warp anything or select a workspace. With hover focus enabled, a window can still take native focus normally; the built-in launcher also follows the pointer with hover focus off. Distro mode, `Super+A`, other focused controls, and app placement after an action keep their existing owners. The launcher content continues to pass its own `screen` and root window to `Win.AppActions`.

## Qualification

From the repository root, using Python with PySide6 and a C++20 compiler:

```sh
scratch=$(mktemp -d) || exit 1
python tests/launcher-targeting/qt_host.py "$scratch/launcher-targeting"
node --test tests/panel-fullscreen/*.test.mjs tests/launcher-workspace/launcher.test.mjs
```

Use a fresh output path. The host mounts the real Caelestia shortcut, release and IPC handlers, screen state, and per-screen drawer state binding. Shell IPC, the OS hook, monitor state and remaining drawer visuals are fixture boundaries. The recording C++ test executes the shipping lookup body with four monitor rectangles, mixed DPI, negative coordinates, a gap, and stale or ambiguous screen mappings. Neither test supplies OS input or proves native Windows placement. For the previous shell, pass `--source-ref <base>` to substitute the earlier shortcut and state files while retaining the same Qt assertions.

On an authorized Windows candidate, check the matching shell and engine together. Start with an ordinary app focused on one display and an empty current workspace on a second, preferably negative-coordinate and differently scaled. Without clicking the empty desktop, move across and verify the foreground HWND, cursor and all current workspace IDs are unchanged before the key tap. Tap each Win key independently and check that the launcher drawer window and search field appear on the pointed display. Move away and tap again to close the existing drawer. Repeat with `qs ipc call drawers toggle launcher`, compare `isOpen launcher`, and verify that another display's fullscreen window does not block the empty display while a fullscreen window on the target does. Check ordinary focused shortcuts and the native `Win+Shift+S` chord separately. The existing Windots hover and cursor-warp settings need no new knob for this route.
