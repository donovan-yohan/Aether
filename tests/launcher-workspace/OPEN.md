# Windows-key launcher: Open, Open here, Go to existing

With Caelestia selected, release **Super**, search, then press **Enter** or click the result. This uses the opening default. A result marked **Run in temporary workspace** uses its per-entry opt-in instead. Right-click or press **Shift+Enter** for one launch without changing any settings:

- **Open** (also **Run normally**) executes the original desktop entry. Windows or the app chooses the window and its location.
- **Open here** targets the invoking display and its selected workspace. A supported closed app starts there. A supported multi-window app opens a new window there without moving its existing windows. A verified single-instance app brings its one eligible managed window here and activates it, or just focuses it if already here. This action never visits its old workspace as a substitute.
- **Go to existing** focuses a verified managed window where it lives; it never launches a process. No matching window is a refusal, not a request to open another one.

**Aether Settings → Panels → Launcher → Opening apps** and the Caelestia launcher panel save these choices independently. **Reset opening defaults** resets only these three settings.

| State | Enter / click default | Other choices |
|---|---|---|
| Closed supported app | Open here | Open |
| Running verified multi-window app | Open here | Open, Go to existing |
| Running verified single-instance app | Go to existing | Open, Open here |
| Unknown capability | Open | No inferred capability |

The direct, argument-free [Notepad++](https://npp-user-manual.org/docs/command-prompt/) adapter uses `-multiInst -nosession`; AetherWM separately verifies the new child’s stable native and managed location. [Greenshot](https://github.com/greenshot/greenshot/blob/main/docs/vNext/autostart.md) has an existing-instance guard; bringing its editor requires one matching live process and one unowned managed root HWND. A tray icon alone is not a window. The adapter checks the installed image under a native Program Files root, not its name in search. A cold unclassified exe may broker to another app: explicit Open here declines instead of guessing. A sole eligible unknown window already **here** may be focused but never moved. Explicit Open remains available for packaged entries, parameterized shortcuts, and other unsupported actions. Terminal entries retain the terminal launcher. Other shell launchers are unchanged.

Bring transfers one unlocked, single-window tile or managed float, not a selected container or a stack. It checks source and destination identity, retained process, managed/native owner, visibility custody and foreground under the WM lock. It refuses special/revealed, monocle, maximized, locked/preselected, ambiguous and conflicting-rule cases rather than moving neighbors. For cross-display moves, the source keeps membership until a synchronous, non-activating placement is observed on the destination display. The geometry writer uses the captured PID/TID through its final owner check; if its per-HWND lane is busy, it does not enqueue a late move. One corrective geometry attempt is permitted only while the original input, owner and source display remain current. Parked, iconic or zoomed windows are not staged across displays. A later peer-layout failure or denied activation can leave the exact window on the destination without completing activation: the readback then says **unconfirmed**. The short presentation wait never queues a focus retry. If input, ownership, destination or foreground changes, or Windows denies foreground, check the app before retrying. No automatic relaunch or return-on-exit. The paired installed-image trust and temporary-launch limits in [README](README.md) apply.

## Reproduce source-level checks

Use a private `TMPDIR` and a macOS Qt 6.10.2 SDK (`QT_ROOT`, including qtbase and qtdeclarative). Run from the repository root:

```sh
node --test tests/launcher-workspace/launcher.test.mjs tests/launcher-workspace/crash-custody.test.mjs
python3 tests/launcher-workspace/open-host.py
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

### Release repair witnesses (parent `d46bb7cb8521062bbe7bc3f8f858212272413177`)

| Probe | Red | Green |
|---|---|---|
| `single-visit-owner` | A stale managed owner still reconciled once and focused HWND 11. | No reconciliation, placement, focus or start. Replacing the ledger after admission (`single-visit-ledgerturn`) is also refused. |
| `single-here-cross-tile-refused` | Injected placement failure left physical display 1 but membership `(1,1)`. | Both refused attempts leave display 1 and source `(0,0)`. Tile and float first-failure/recovery cases settle on display 2, `(1,1)`, foreground 11; a superseding click leaves the source alone. A staged tile never queues a second native placement. |
| `single-here-cross-{tile,float}-writerstale` | In a mutation control, replacing the final captured-owner comparison with a fresh owner comparison let replacement `(11,9)` reach the write in both cases. | The real write count is zero in both. The busy-lane cases drain the original turn after the request and check for zero late writes. |
| `multi-normal-offline-unreadable` | `pipe-attempt`, `unavailable`, no ordinary execution. | `ordinary`, one desktop-entry execution, no pipe attempt. Mixed choices exercise closed, capable and single independently; placement and lost receipts do not invoke ordinary Open. |
| `reservation-host.py --numbered` | `E0433`: generated reservation source included `super::ipc` and `crate::state`. | Reservation extraction ends before the launcher publication helper. The original ordinary, retirement and numbered assertions execute unchanged. |

Geometry attempts are bounded, not the wall time of an individual synchronous Win32 call to a hung application. Host tests are not evidence for native HWND recycling within the same PID/TID, physical display/DPI behavior, or installed-app responsiveness.

**Native gate remains separate:** on an explicitly authorized isolated Windows desktop with matching engine, config plugin, and WM, use the actual bare Win key, Enter/click/menu, and two displays. Test Notepad++ closed and running on a different workspace; record the original HWND remaining in place and the new PID/HWND on the selected workspace. Then switch the multi-window setting to Visit. For single-instance, compare a managed editor here, on another workspace, and tray-only; compare all three single-instance defaults, including Open here, and verify the exact existing HWND moved. Test an unknown image, ordinary activation, cancelled/stale input, an existing fixed placement rule, and the saved settings after restart. Do not substitute the host model for these observations.
