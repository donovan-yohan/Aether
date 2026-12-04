# Windows AetherWM startup

A packaged Aether launch can start its installed AetherWM from the saved Windows settings before Quickshell loads the desktop QML. This advances tiling and its native hotkeys, not the shell's own panels or shortcuts. AetherWM still starts only in an interactive Windows session. Quickshell remains its launch owner; do not add a second WM startup task.

The fast path requires the normal Aether shell and the installed AetherWM executable and client. Disabled tiling, unreadable settings, alternate shells and other WM installs keep the normal settings-driven path. AetherWM still reads its own mode and layout files.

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

The fixture uses the production settings reader; its files are not runnable Windows apps. On Windows, use a fresh sign-in with the packaged shell and the standard AetherWM install. Compare the `qsw.exe` and `aetherwm.exe` start times with the shell's `Configuration Loaded` event. Verify there is one WM, the saved mode is active, a native tile binding works, and the shell connects to it. Repeat with tiling disabled and with an already-running instance to check that startup doesn't add a process. Process creation alone is not a hotkey or visible-frame readiness measurement.
