# Modifier drag destination checks

Run the production route identity, drag mailbox, and placement-lane tests on the host from the repository root:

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

For same-monitor resize, the real preview reports its settled width/height change from button-down in the same placement turn. Button-up contributes the route, not another resize request. The native fixture limits a requested +96 px to +32 px, retiles to the original bounds after publication, and requires the WM to apply the captured +32 px to the grabbed tile. It also verifies that both the floating layer and another tile's remembered selection survive success and an operation error.

## Recovery and placement ordering

Run `python3 tests/modifier-drag/cloak-host.py` for the Explorer cloak and named-special foreground regressions. The fixture runs the actual Window visibility methods, named-special producers and placement adapter against the production per-HWND queue with recorded Win32 calls. It checks restore → layout → foreground attempt, idle caller-thread behavior, and cancellation after hide, move, hide/reopen, a newer named show, ordinary foreground activation, or a transfer to the canvas. It also hides while the final layout call is held, before the foreground attempt. This does not run Explorer or prove Windows grants foreground.

The canvas push/release fixture starts from a recorded outbound slide home. Re-pushing an existing member keeps that home and leaves the final hide to the slide; release clears the home and a new canvas member cannot inherit one. Moving a named member to the canvas removes its authority to attempt named foreground. Canvas slide activation itself is unchanged and not exercised here.

Run `python3 tests/modifier-drag/quit-host.py` for the production quit boundary with recording Win32 stand-ins. It holds the selected HWND's older turn and then the final uncloak, show, or unpark itself; the exit boundary cannot pass until that call returns. It also checks Ctrl-C, ignore-restore, unrelated lanes, and an unrelated inline hide. A stalled selected HWND is reported after two seconds and normal quit continues waiting for its turn; this is intentional, not cancellation or a claim that admission restored visibility. A forced process termination can still abandon restoration.

The Windows runner exercises both held-callback regressions through the single-event dispatcher used by the production listener. Each test requires a matching target `WM_WINDOWPOSCHANGED`, keeps it blocked, and checks unrelated WM admission; repark also checks a different HWND's park-ledger read. It then verifies final bounds, unchanged focus, peers, membership and park journal. The pre-recovery-fix baseline held the WM lock for both callbacks and the park ledger for repark.

Each of the four recovery fixtures relaunches only its exact test in a fresh process, so the production journal writer uses that child's private test data root. The no-write cases compare the full journal bytes against a valid noncanonical sentinel; the newer-placement cases still require a real durable write. Pre-native gates are keyed by HWND and cleaned up by their owning fixture.

Two more Windows cases pause the admitted recovery **before** Win32 entry. A newer park after a visible rollback and a newer unpark/retile after repark must be accepted without moving the target out of FIFO order. These cases positively observe the old native callback, then read actual bounds, park origin and journal after the production lane drains. A newly parked tile must later restore to the real slot, not the displaced preview. The `placement_lane::tests` exercise the same queue separately, including preceding nonblocking writes and invalidation of a delayed animation callback.

For a narrowly scoped console replay of the native cases, use the runner above; its `process_event::tests` filter includes all four recovery cases, and it keeps the original route, move, resize and mailbox checks. The runner needs an interactive desktop and a short existing writable temp parent. For example, when `C:\t` already exists:

```powershell
powershell -NoProfile -File tests/modifier-drag/run-windows.ps1 -TempRoot C:\t
```

The per-HWND order is for cooperating AetherWM writers only. An independent process (including InfiniteDesk when its canvas lease is active), the HWND owner, or system-driven placement is not serialized by this queue. An entered synchronous Win32 call is not cancellable; its target remains occupied until native return, without taking the placement registry, WM or park map through the callback.
