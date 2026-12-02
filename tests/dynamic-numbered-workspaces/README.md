# Numbered-workspace checks

From the repository root, run `python3 tests/dynamic-numbered-workspaces/host.py` with `rustc` on PATH. It compiles and executes the current production config parser, bind table and matching, numeric dispatch, monitor focus/move/settlement, overview snapshot/route resolution, and IPC membership/event diff against small Win32-free adapters. The close fixture removes the last model HWND before running settlement; it does not deliver a native Destroy event. `--without-retirement-fence` removes one line only in the temporary build and must fail at the reused-route assertion. Neither invocation installs or starts a window manager.

- The config fixture runs the Hypr reload/keyword IPC arms with production config application and workspace allocation. It checks capacity and pause refusal, existing/fresh master/scrolling/dwindle settings, runtime keyword composition and a held reload competing with either another reload or a keyword. Its display cases also exercise real `.conf` includes, duplicate/colliding aliases, manual and retirement behavior, monitor-local retiling admission, and cache readoption with synthetic Windows identities. Native display enumeration and retiling remain fixture boundaries.
- `python3 tests/dynamic-numbered-workspaces/host.py --ownership` selects the physical-ownership cases. It executes the production display-connection arm, allocation and cache admission with synthetic observations, plus the live swap/state-restore methods, layout setters/rules and reload consumer. The adapter removes the settle sleep and observes native focus/retile calls without performing HWND operations.
- `python3 tests/dynamic-numbered-workspaces/canvas-host.py` runs the Canvas transition and shown observer. It checks capacity, a focus error and no-op, exact selection, and release of a delayed leave after closing and reopening Canvas on the same slot. Native focus, slide and signaling are fixture boundaries; the worker is held before invoking its real leave body.
- `python3 tests/launcher-workspace/reservation-host.py --numbered` executes real focus and reservation/release bodies after visiting workspace 10 then 1. Ordinary and `--retirement` are the off-mode controls.
- `python3 tests/desktop-reveal/run-host.py` and `python3 tests/desktop-reveal/run-input-event-host.py` cover the retained reveal and input-event cases.

To replay against a compatible predecessor, extract its `aetherwm/komorebi/src` into a separate scratch checkout. Point the config and Canvas drivers at that checkout using `AETHER_PROBE_SOURCE`, and use `--source <checkout> --numbered` with the launcher driver. The runners do not require Git history for their ordinary current-source checks.

The Windows type/build-graph check from `aetherwm/` is `cargo check --locked --offline --target x86_64-pc-windows-msvc -p komorebi -p komorebic --tests`.

For an attended acceptance pass with an isolated Windows configuration:

1. Leave the option off and verify no new Alt-digit bind; enable `general:dynamic_numbered_workspaces` and reload. Check `hyprctl binds` for Alt+9 and Alt+0, and verify an explicit release-only Alt+digit and a `--hyprland-alt` alias still win.
2. On the second monitor of a two-monitor session, press Alt+9. `hyprctl -j workspaces` and the workspace event socket should report ID 19, not IDs 12–18. Alt+0 should create ID 20 and retire ID 19 if it is empty; Alt+9 should create ID 19 again. Check monitor 1 did not change selection.
3. Populate workspace 9, switch away, and verify it stays. Move its last window away or close it while inactive, then observe ID 19 disappear without shifting a populated higher ID. Check a named or `workspace = 17, persistent:true` rule remains. Repeat with a floating, monocle and maximized window as the last member.
4. Open the native overview with gaps in the numbers. Click a visible non-contiguous card; it must select the real workspace number on the right monitor. Drag an eligible tile to an inactive visible workspace and check membership without following. A card captured before retirement must not act on the next incarnation of that number. Also exercise desktop reveal/return and a launcher reservation across a switch.

The host checks do not establish Windows keyboard-hook delivery, named-pipe transport, native HWND close/focus, overview pixels or an attended desktop interaction.
