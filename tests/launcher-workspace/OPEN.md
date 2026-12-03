# Windows-key launcher: Open, Open here, Go to existing

With Caelestia selected, release **Super**, search, then press **Enter** or click the result. This uses the opening default. A result marked **Run in temporary workspace** uses its per-entry opt-in instead. Right-click or press **Shift+Enter** for one launch without changing any settings:

- **Open** (also **Run normally**) executes the original desktop entry. Windows or the app chooses the window and its location.
- **Open here** targets the invoking display and its selected workspace. A supported closed or multi-window app can open a new standalone tile there without moving its existing app windows. If the destination would append the window to a stack, the app opens normally on its actual display and Aether cannot confirm **Open here**. A verified single-instance app brings its one eligible managed window here and activates it, or just focuses it if already here. This action never visits its old workspace as a substitute.
- **Go to existing** focuses a verified managed window where it lives; it never launches a process. No matching window is a refusal, not a request to open another one.

**Aether Settings → Panels → Launcher → Opening apps** and the Caelestia launcher panel save these choices independently. **Reset opening defaults** resets only these three settings.

| State | Enter / click default | Other choices |
|---|---|---|
| Closed supported app | Open here | Open |
| Running verified multi-window app | Open here | Open, Go to existing |
| Running verified single-instance app | Go to existing | Open, Open here |
| Unknown capability | Open | No inferred capability |

The direct, argument-free [Notepad++](https://npp-user-manual.org/docs/command-prompt/) adapter uses `-multiInst -nosession`; AetherWM separately verifies the new child’s stable native and managed location. [Greenshot](https://github.com/greenshot/greenshot/blob/main/docs/vNext/autostart.md) has an existing-instance guard; bringing its editor requires one matching live process and one unowned managed root HWND. A tray icon alone is not a window. The adapter checks the installed image under a native Program Files root, not its name in search. A cold unclassified exe may broker to another app: explicit Open here declines instead of guessing. A sole eligible unknown window already **here** may be focused but never moved. Explicit Open remains available for packaged entries, parameterized shortcuts, and other unsupported actions. Terminal entries retain the terminal launcher. Other shell launchers are unchanged.

For a repeatable profile, select **Mix & match → Launcher → Caelestia** (`mixLauncher: "caelestia"` in `windows.json`). In `shell.json`, keep `launcher.closedAction: "here"`, `launcher.multiWindowAction: "here"`, and `launcher.singleInstanceAction: "visit"` to preserve old single-instance window locations. Do not include the app's desktop-entry ID in `launcher.temporaryWorkspaceApps` if you want Enter/click to use the current workspace. The Aether appearance preset can choose DMS; its launcher is not this route. Neither the Caelestia dashboard nor Aether Home dashboard is a separate desktop-app picker.

Before the child resumes, the request can still refuse stale foreground, workspace, or navigation. After resume, the first-tile guarantee applies only when the destination’s effective window policy creates a standalone container. It targets the saved display and its still-selected workspace even if focus changes elsewhere. If the destination would append to a stack, the same launched window follows the ordinary policy of its actual workspace, including normal stacking there. The result is **unconfirmed**; Aether neither moves it to the requested display nor launches it again. Aether does not switch the focused monitor to place it. If that workspace is no longer selected, a matching placement rule takes precedence, the target is revealed/locked/fullscreen, or the first native root cannot be verified, the already-released launch is **unconfirmed**. Do not infer success from a different window from that process or from an existing app window. A floating/window-rule profile may have its own native placement behavior. Aether only follows a genuine, still-current native foreground event for the exact admitted window; the launch does not activate it. First placement stages the child and peer rectangles without changing peer visibility. If the child leaves during that turn, Aether restores the staged peer rectangles and admits only the same surviving child under ordinary policy on its actual display. Busy geometry or a layout that would require changing scrolling visibility is left to ordinary policy; the launcher reports unconfirmed rather than promising a tile. Aether never retries after release.

Bring transfers one unlocked, single-window tile or managed float, not a selected container or a stack. It checks source and destination identity, retained process, managed/native owner, visibility custody and foreground under the WM lock. It refuses special/revealed, monocle, maximized, locked/preselected, ambiguous and conflicting-rule cases rather than moving neighbors. For cross-display moves, the source keeps membership until a synchronous, non-activating placement is observed on the destination display. The geometry writer uses the captured PID/TID through its final owner check; if its per-HWND lane is busy, it does not enqueue a late move. One corrective geometry attempt is permitted only while the original input, owner and source display remain current. Parked, iconic or zoomed windows are not staged across displays. A later peer-layout failure or denied activation can leave the exact window on the destination without completing activation: the readback then says **unconfirmed**. The short presentation wait never queues a focus retry. If input, ownership, destination or foreground changes, or Windows denies foreground, check the app before retrying. No automatic relaunch or return-on-exit. The paired installed-image trust and temporary-launch limits in [README](README.md) apply.

An authenticated first float still honors configured centering and resize when its route is current. This first center is synchronous and non-activating, and the WM adds membership only after rechecking the same owner and display. A busy lane, a failed center, or a changed owner/display leaves this event unconfirmed, without a delayed center or relaunch.

A physical-workspace fallback that would create a tile uses the same first-layout writer, but cannot move the child back to a display it has already left. It measures the ordinary split before editing the model and publishes the proposed layout and tree only on successful admission. The one-shot route does not retry if safe staged placement is unavailable (for example, a live reveal visit or a layout requiring visibility changes); later ordinary window events are unaffected.

If a peer loses its captured PID/TID during first-tile planning or placement, the result is **unconfirmed**. Aether will not write to the replacement or add the child to the stale layout in that event. If the child is on a different valid display, its ordinary workspace can still admit it once. If it is on the affected workspace, Aether waits for ordinary window events instead of retiling the stale peer.

## Reproduce source-level checks

Use a private `TMPDIR` and a macOS Qt 6.10.2 SDK (`QT_ROOT`, including qtbase and qtdeclarative). Run from the repository root:

```sh
node --test tests/launcher-workspace/launcher.test.mjs tests/launcher-workspace/crash-custody.test.mjs
python3 tests/launcher-workspace/open-host.py
python3 tests/launcher-workspace/first-admission-host.py
python3 tests/launcher-workspace/float-deadline-host.py
cmake -S tests/launcher-workspace/open-settings -B "$TMPDIR/prefs" -DCMAKE_PREFIX_PATH="$QT_ROOT"
cmake --build "$TMPDIR/prefs" -j4
ctest --test-dir "$TMPDIR/prefs" --output-on-failure
for f in shell/modules/launcher/{Content,ResultActions,ResultMenu,items/AppItem,services/Apps}.qml shell/modules/aethersettings/{PiecePage,LauncherOpenSection}.qml shell/modules/nexus/pages/panels/LauncherPanel.qml; do
  "$QT_ROOT/libexec/qmlcachegen" --only-bytecode -o "$TMPDIR/$(basename "$f")c" "$f" || exit 1
done
(cd aetherwm && cargo check --locked --target x86_64-pc-windows-msvc -p komorebi -p komorebic --tests)
```

`open-host.py` connects the C++ transmitting function/adapter to the Rust receiver on real private pipes. Native enumeration, custody, window/WM effects and clock-sized waits are fixture boundaries. It exercises the production membership transfer and GUI ordinary-dispatch decision with recording native/collection boundaries. It checks exact source removal, destination and peer membership, foreground, no extra start or unauthorized move, including a pre-existing window on another workspace, a late second window, unplug/navigation/ABA/canvas/foreground changes, rule diversion and lost confirmation. The native-geometry fixture runs the real placement lane, cross-display geometry calculation, workspace tile-writer selection and pre-`SetWindowPos` owner check. Win32 reads/writes are recorded boundaries, not a desktop. Use `OPEN_CASE=single-here-cross-tile-refused python3 tests/launcher-workspace/open-host.py` to isolate a case; omitting `OPEN_CASE` runs all cases. Offline ordinary cases prohibit even an attempt to open the WM pipe. The settings fixture mounts the production section/row handlers against the real `LauncherConfig`, settings tree, serializer and loader; unrelated page chrome and other root settings are omitted. It tests all eighteen combinations, the reset button, and private JSON reload. No operator config is loaded. Also run the regression commands in [README](README.md), plus `python3 tests/launcher-workspace/reservation-host.py --numbered`.

For a Windows C++ translation-unit check (not linking or a package), with LLVM-MinGW `x86_64-w64-mingw32-clang++` on PATH and `h` the Windows Qt 6.10.2 MinGW include directory:

```sh
for f in temporary_app_launch app_actions; do
  x86_64-w64-mingw32-clang++ -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 -DWINVER=0x0A00 -std=c++20 -I"$h" -I"$h/QtCore" -I"$h/QtGui" -I"$h/QtNetwork" -I"$h/QtQml" -I"$h/QtQmlIntegration" -I"$h/QtQuick" -c engine/src/windows/system/$f.cpp -o "$TMPDIR/$f.obj" || exit 1
done
```

`AETHER_TEST_FILTER=review_ python3 tests/launcher-workspace/first-admission-host.py` isolates the chooser replay, rule-time display/owner changes and layout-peer replacement schedules. It compiles the event consumer's defer/ignore/admission sections, chooser queue/bind/receipt, and first-tile planner and grouped writer. HWND facts, rule timing, layout rectangles and native effects are controlled boundaries, not signed-in Windows observations. `AETHER_PROBE_SOURCE` can point it at an archive of exact predecessor `bd4041022c0fe25b9778ff6476d4572b44182280` to see the defect paths with the same fixture.

`AETHER_TEST_FILTER=custody_ python3 tests/launcher-workspace/first-admission-host.py` exercises the production first-center geometry, ordinary submit, owner-checked writer, and final peer/child commit fence against recorded native effects. Use `AETHER_PROBE_SOURCE` with an archive of exact predecessor `5b26dac42cb61eb5fff1c27825435e9acde8c7c8` to reproduce the stale-owner and stale-display failures.

`AETHER_TEST_FILTER=split_custody_ python3 tests/launcher-workspace/first-admission-host.py` drives the real mouse-side measurement, container insertion, dwindle split, grouped writer and fallback caller. It records a child leaving or being replaced during the fallback cursor read and also checks a move at the actual native writer and a stable split on the indicated side. `AETHER_PROBE_SOURCE` can replay the same fixture against exact `5b0b06baeaea37025863d3fd377f8b1ecf5a6463`.

### Release repair witnesses (parent `d46bb7cb8521062bbe7bc3f8f858212272413177`)

| Probe | Red | Green |
|---|---|---|
| `single-visit-owner` | A stale managed owner still reconciled once and focused HWND 11. | No reconciliation, placement, focus or start. Replacing the ledger after admission (`single-visit-ledgerturn`) is also refused. |
| `single-here-cross-tile-refused` | Injected placement failure left physical display 1 but membership `(1,1)`. | Both refused attempts leave display 1 and source `(0,0)`. Tile and float first-failure/recovery cases settle on display 2, `(1,1)`, foreground 11; a superseding click leaves the source alone. A staged tile never queues a second native placement. |
| `single-here-cross-{tile,float}-writerstale` | In a mutation control, replacing the final captured-owner comparison with a fresh owner comparison let replacement `(11,9)` reach the write in both cases. | The real write count is zero in both. The busy-lane cases drain the original turn after the request and check for zero late writes. |
| `multi-normal-offline-unreadable` | `pipe-attempt`, `unavailable`, no ordinary execution. | `ordinary`, one desktop-entry execution, no pipe attempt. Mixed choices exercise closed, capable and single independently; placement and lost receipts do not invoke ordinary Open. |
| `reservation-host.py --numbered` | `E0433`: generated reservation source included `super::ipc` and `crate::state`. | Reservation extraction ends before the launcher publication helper. The original ordinary, retirement and numbered assertions execute unchanged. |

Geometry attempts are bounded, not the wall time of an individual synchronous Win32 call to a hung application. Host tests are not evidence for native HWND recycling within the same PID/TID, physical display/DPI behavior, or installed-app responsiveness.

### Combined main and post-relayout rollback

Merge `236b7d33cd235c74979c4f476aacf1cccd4271ae` has first parent `b2666f473581cc711690a935eeabe2e8da7e3bdd` and second parent `00c1f4914f1dc61b8832725d11aec8cef1218b34` (#12 and #14). Full regular/display placement, partial launcher placement, and read-only projection are distinct. A pre-configuration no-op cannot retire pending display work. A Columns→Rows threshold test distinguished the displaced axis in the launcher preview: the old tile started at y=300 instead of y=328. The read-only planner now agrees with the explicit Rows control and leaves the prior layout, resize deltas, focus, and native placement count unchanged. The ownership suite separately exercises pending work across overview and launcher updates, abort, ordinary completion and physical display-handle renewal.

The independent `placement-readback-probe.py` (SHA-256 `c164ecf6fe8a7d664d972c5d011313ee3f49ea01e8ed9cf6d687cbf2bb700748`) injects a return to physical display 1 **after** observing a successful landing on display 2, during source layout. On frozen `b2666f4` its defect oracle passes: model `(1,1)`, physical `1`, one write, no focus. On the repair the unchanged defect oracle fails exactly on expected `(1,1)` versus actual `(0,0)`. Replaying all four unchanged schedules with only the returned case's expected membership changed to `(0,0)` passes. The unrelated pre-existing mismatch still refuses with zero writes; a layout error without a physical return leaves destination membership alone.

The permanent host cases cover tile and float, bounce during either layout, source error or success, a newer click, replaced owner, second eligible root, retired source/destination identity, and a third display. Only the original, unambiguous source/destination can be reconciled. Rollback returns `unconfirmed`; it restores membership without sending another native move or focus. A fresh explicit invocation in the **same manager** then lands on `(1,1)` / display 2 and focuses the target: two total writes across two user requests; zero starts or workspace visits. There is no general authority to repair arbitrary pre-existing model/physical splits or continuously chase a window after request completion.

```sh
python3 tests/dynamic-numbered-workspaces/host.py
python3 tests/dynamic-numbered-workspaces/host.py --ownership
python3 tests/overview-layout/run-host.py
python3 tests/overview-layout/source-pick-host.py
python3 tests/launcher-workspace/open-host.py
# Select one of the permanent two-invocation tests:
OPEN_CASE=single-here-cross-tile-bounce-freshlaunch-xfer python3 tests/launcher-workspace/open-host.py
# Reproduce focus moving away between release and the child's first Show:
OPEN_CASE=multi-cross-aftergrant-focus python3 tests/launcher-workspace/open-host.py
```

On the source predecessor this last schedule launches once but admits the child on A `(0,0)` and cannot confirm. With the explicit target, the admission and readback are B `(1,1)` / display 2 while the existing HWND and newer foreground stay on A. The host additionally exercises FocusChange arriving before Show, a failed tile write, destination selection changing after release, a broker without an owned window, and a physically misplaced first HWND next to a correctly placed second root from the same process. These are injected effects; only the recorded target and owner handling are source-proven on macOS.

**Native gate remains separate:** on an explicitly authorized isolated Windows desktop with matching engine, config plugin, and WM, use the actual bare Win key, Enter/click/menu, and two displays. Test Notepad++ closed and running on a different workspace; record the original HWND remaining in place and the new PID/HWND on the selected workspace. Then switch the multi-window setting to Visit. For single-instance, compare a managed editor here, on another workspace, and tray-only; compare all three single-instance defaults, including Open here, and verify the exact existing HWND moved. Test an unknown image, ordinary activation, cancelled/stale input, an existing fixed placement rule, and the saved settings after restart. Do not substitute the host model for these observations.
