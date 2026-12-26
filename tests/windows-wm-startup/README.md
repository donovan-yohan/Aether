# Windows AetherWM startup

A packaged Aether launch can start a compatible installed AetherWM from the saved Windows settings before Quickshell loads the desktop QML. This advances native tiling and hotkeys, not the shell's own panels. The provisional WM holds its `exec-once` and `exec` commands until the loaded shell accepts the exact child with matching settings. Cancellation restores windows without saving the provisional state over the predecessor's state. Quickshell remains the launch owner. There is no second Windows startup task.

The fast path requires the stock top-level Aether config and the standard AetherWM install. Disabled tiling, unreadable settings, alternate/custom entry points, and other WM installs keep the normal settings-driven path. Older AetherWM binaries decline the internal flag and then receive the normal launch. Legacy `komorebi.json`, `.ps1`, and `.ahk` startup retains its ordinary order.

Windows can refuse foreground permission to a WM started while another app owns the foreground, which is ordinary at sign-in. AetherWM logs the refusal and keeps starting. Its log opens before any other startup work, so a failed start leaves its reason in `%TEMP%\komorebi.log.<UTC date>`. If a WM from the normal settings-driven launch exits with an error within 15 seconds, Quickshell starts it again, up to three normal starts. A clean exit is never restarted. A provisional WM that fails before adoption falls back to those three starts. One that fails after adoption is not retried.

## Tests

Build the settings and installation fixture with a C++20 compiler and Qt Core. For example, on macOS with Homebrew Qt Base:

```sh
qt=$(brew --prefix qtbase)
out=$(mktemp -d)
clang++ -std=c++20 -Wall -Wextra -Werror -I"$qt/include/QtCore" -I"$qt/include" \
  -F"$qt/lib" tests/windows-wm-startup/startup.cpp -framework QtCore \
  -Wl,-rpath,"$qt/lib" -o "$out/wm-startup-test"
"$out/wm-startup-test"
```

The fixture uses the production settings reader and handoff policy. Run the Win32 wait/accept/cancel tests with `cargo test -p komorebi --lib early_shell::tests` from `aetherwm/` on Windows. `python3 tests/modifier-drag/quit-host.py` exercises a refused native-restore fixture followed by the provisional child's automatic, graceful retry.

To check a foreground refusal, use the signed-in session while an `aetherwm.exe` is already running there. An SSH session will not do: it has no foreground to protect, so Windows grants the permission. From a hidden, non-elevated scheduled task, set `SPI_SETFOREGROUNDLOCKTIMEOUT` to its sign-in value of 2147483647 and require `AllowSetForegroundWindow` to fail for the task's own process. Then start the new `aetherwm.exe` with its own `TEMP`. Its log must show the refusal as a warning, then `already running` as the reason for exit code 1. Afterwards send an empty mouse input and put the timeout back.

For a signed-in smoke test, compare `qsw.exe` and `aetherwm.exe` creation times to `Configuration Loaded`. While QML is delayed, check a native WM binding and verify no shell-directed startup command fires. After load, require the same WM PID, the saved mode, a live shell connection, and one receipt from a startup command addressed to a QML IPC handler. Repeat with changed or disabled settings, an already-running WM, and an older WM binary. In the shell replacement case, hold restoration until the new shell loads settings; require no new WM before the old one exits and a normal launch afterwards. Process creation alone is not evidence of usable hotkeys or a visible frame.
