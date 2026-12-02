# Open and Open here (Caelestia launcher on Windows)

The bundled bare Super release selects `caelestia:launcher`. With the Caelestia launcher selected, Enter and row click run **Open**. App actions (right-click or Shift+Enter) also offer **Open here** and **Run normally**. Another shell selected via Mix & match keeps its own launcher. A per-entry temporary-workspace preference still wins for default activation; its menu also offers explicit Open without that preference.

In **Aether Settings → Panels → Launcher → Opening apps** (also in the Caelestia launcher settings panel), choose independently:

| App state | Default Open | Alternative |
|---|---|---|
| Closed | New app on the invocation workspace | Normal placement |
| Verified multi-window app running | New window here | Visit existing |
| Verified single-instance app running | Visit existing | Stay and notify |

**Open here** never uses the Visit or ordinary activation route. It can focus a sole verified, visible window already here. If that cannot be established, it declines; choose Open or Run normally explicitly. A failed post-release readback is *unconfirmed*, not permission to start again.

Only direct local GUI executables and deterministic, argument-free shortcuts are eligible. An installed [Notepad++](https://npp-user-manual.org/docs/command-prompt/) entry uses `-multiInst -nosession` to start a separate process without restoring the normal session. The flag is not a placement receipt: AetherWM admits only the exact child, and requires stable managed/native window association on the captured workspace/display. [Greenshot](https://github.com/greenshot/greenshot/blob/main/docs/vNext/autostart.md) has a running-instance guard. Visiting requires an actual managed root window; tray-only is not a visit target. Both classifications require the expected image under a native Program Files root. A running unclassified app is **not** classified as single-instance: Open may visit a verified window; Open here never duplicates it. A cold unclassified app may be started once by Open, but explicit Open here declines possible brokers. Packaged entries, parameterized shortcuts, elevated/unverifiable targets, stale selections and incompatible/unavailable WM pairs have no implicit fallback. Terminal entries retain the existing terminal launch.

The launch surface must still own the native foreground. An open request captures the screen device and workspace incarnation before dismissal, does not allocate a workspace, and has no return-on-exit handler. Existing rules win. Refusal does not move existing windows, and a delayed/lost acknowledgement is never replayed. The paired installed-image trust and temporary-launch limitations in [README](README.md) apply.

## Reproduce source-level checks

Use a private `TMPDIR` and a macOS Qt 6.10.2 SDK (`QT_ROOT`, including qtbase and qtdeclarative). Run from the repository root:

```sh
node --test tests/launcher-workspace/launcher.test.mjs tests/launcher-workspace/crash-custody.test.mjs
python3 tests/launcher-workspace/open-host.py
cmake -S tests/launcher-workspace/open-settings -B "$TMPDIR/prefs" -DCMAKE_PREFIX_PATH="$QT_ROOT"
cmake --build "$TMPDIR/prefs" -j4
ctest --test-dir "$TMPDIR/prefs" --output-on-failure
for f in shell/modules/launcher/{Content,ResultActions,ResultMenu,services/Apps}.qml shell/modules/aethersettings/{PiecePage,LauncherOpenSection}.qml shell/modules/nexus/pages/panels/LauncherPanel.qml; do
  "$QT_ROOT/libexec/qmlcachegen" --only-bytecode -o "$TMPDIR/$(basename "$f")c" "$f" || exit 1
done
(cd aetherwm && cargo check --locked --target x86_64-pc-windows-msvc -p komorebi -p komorebic --tests)
```

`open-host.py` connects the C++ transmitting function/adapter to the Rust receiver on real private pipes. Native enumeration, custody, window/WM effects and clock-sized waits are fixture boundaries. It asserts no extra start or movement, including a pre-existing window on another workspace, a late second window, unplug/navigation/ABA/canvas/foreground changes, rule diversion and lost confirmation. The settings fixture mounts the production section/row handlers against the real `LauncherConfig`, settings tree, serializer and loader; unrelated page chrome and other root settings are omitted. It tests all eight combinations and rereads the private JSON. No operator config is loaded. Also run the regression commands in [README](README.md), plus `python3 tests/launcher-workspace/reservation-host.py --numbered`.

For a Windows C++ translation-unit check (not linking or a package), with LLVM-MinGW `x86_64-w64-mingw32-clang++` on PATH and `h` the Windows Qt 6.10.2 MinGW include directory:

```sh
for f in temporary_app_launch app_actions; do
  x86_64-w64-mingw32-clang++ -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 -DWINVER=0x0A00 -std=c++20 -I"$h" -I"$h/QtCore" -I"$h/QtGui" -I"$h/QtNetwork" -I"$h/QtQml" -I"$h/QtQmlIntegration" -I"$h/QtQuick" -c engine/src/windows/system/$f.cpp -o "$TMPDIR/$f.obj" || exit 1
done
```

**Native gate remains separate:** on an explicitly authorized isolated Windows desktop with matching engine, config plugin, and WM, use the actual bare Win key, Enter/click/menu, and two displays. Test Notepad++ closed and running on a different workspace; record the original HWND remaining in place and the new PID/HWND on the selected workspace. Then switch the multi-window setting to Visit. For single-instance, compare a managed editor here, on another workspace, and tray-only; toggle Stay. Test an unknown image, ordinary activation, cancelled/stale input, an existing fixed placement rule, and the saved settings after restart. Do not substitute the host model for these observations.
