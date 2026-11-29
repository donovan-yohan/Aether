# Modifier drag destination checks

Run the production route identity and native drag mailbox tests on the host from the repository root:

```sh
(
    set -eu
    out=$(mktemp -d "${TMPDIR:-/tmp}/modifier-drag.XXXXXX")
    trap 'rm -rf -- "$out"' EXIT
    rustc --edition=2024 -Dwarnings --test tests/modifier-drag/host.rs -o "$out/modifier-drag-host"
    "$out/modifier-drag-host" --test-threads=1
)
```

On an interactive Windows test session, from the repository root:

```powershell
powershell -NoProfile -File tests/modifier-drag/run-windows.ps1
```

`modifier_release_routes_through_real_consumer_after_destination_changes` uses real Win32 windows and the shipping button-up capture and `WindowManager::process_event`; the source monitor is a deterministic fixture record and the destination uses the real `MonitorFromPoint` handle. The release-to-consumer barrier covers both move and resize of a nonfocused tile. An unchanged target, a same-incarnation A→B→A revisit, and an index shift after removal of a preceding slot must transfer the grabbed tile. Selecting a different existing workspace or allocating and selecting a new workspace must reject the release, as must same-slot replacement, reconciliation-style cache clone, monitor change, and WM-lock contention. These cases must not transfer or focus anything and must restore the previewed tile's native bounds. The allocation case is not a launcher or handshake test.

Use the interactive desktop and an existing WM that ignores `OPContainerClass` (no forced manage rule for it), or a desktop without a running WM. If the default temporary path is too long for the fixture socket, pass `-TempRoot` with a short writable directory. Unit tests write recovery state under their own temporary data directory. The runner removes that directory after all test processes have exited, including on assertion failure.

This is not a physical two-display hook/gesture run. For that, verify both real modifier buttons on a tiled nonfocused window, interpose target-workspace navigation or a launcher reservation between button-up and apply, then inspect native foreground, tile geometry, and membership on both displays.

The mailbox tests also hold a resize preview, queue newer samples, and require the last sample to drain before release publication. A denied placement cancels at the original button-up point. The Windows consumer matrix includes a source workspace that parks the grabbed HWND before a late native placement (move and resize); it checks the park coordinates and unchanged restore point, focus, peers and membership. The same-monitor consumer test also queues a real tile drop, removes that tile into monocle or maximized state, and checks that the ordinary peers do not swap.
