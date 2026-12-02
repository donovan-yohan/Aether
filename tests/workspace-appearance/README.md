# Workspace appearance checks

From the repository root:

```sh
node --test tests/workspace-appearance/policy.test.mjs
python3 tests/workspace-appearance/startup_display_host.py
python3 tests/workspace-appearance/discovery_host.py
python3 tests/workspace-appearance/qt_repair_host.py /absolute/private/qt-fade fade
python3 tests/workspace-appearance/wm_host.py /absolute/private/wm-green
python3 tests/workspace-appearance/wm_host.py /absolute/private/wm-red --predecessor-control # expected failure: no v1 token
python3 tests/workspace-appearance/qt_host.py /absolute/private/qt-green
python3 tests/workspace-appearance/qt_host.py /absolute/private/qt-red --broadcast-control # expected failure: peer notified
QT_SCALE_FACTOR=1 python3 tests/workspace-appearance/qt_repair_host.py /absolute/private/qt-decode-1x decode
QT_SCALE_FACTOR=2 python3 tests/workspace-appearance/qt_repair_host.py /absolute/private/qt-decode-2x decode
python3 tests/workspace-appearance/qt_repair_host.py /absolute/private/qt-handoff handoff
for case in startup steady fences transport secondary-workspaces secondary-clients secondary-fences client-events; do
  python3 tests/workspace-appearance/wm_refresh_host.py "/absolute/private/wm-$case" "$case" || exit
done
```

Use new output paths. The Rust host fixture needs `cargo +stable` and locally cached `serde_json`. It runs the exact WM JSON model and producer tests with only Win32 leaf reads replaced. The Qt fixture needs PySide6 with Qt Quick. It exercises exact production wallpaper owner, screen registry, profile policy, numbered workspace widget and search component. Platform monitor/WM/file reads, skin services and inherited wallpaper are fixture inputs. Both synthetic displays deliberately have the same Qt friendly name; the join must use their different GDI sources and PnP target identities. The selected Windows file URLs are remapped to real temporary host stills for the paint test. It measures decoded image size via the Qt image item, verifies palette-only and wallpaper-only routes, and separately samples software-rendered pixels. Report native Windows separately.

The repair fixture runs the exact appearance owner and inherited backing with real Qt stills and controlled inherited media readiness. It checks decoded extent separately from cover/clipping pixels, including Qt density-qualified assets, and compares healthy cold inherit, deadline fallback, and physical retirement. The C++ fixture compiles the production refresh and publication methods, `wmApply` admission, or request body using `clang++` and recording façades. It exercises coalescing, recovery without another event after either secondary reply fails, sustained rejection and the retry cap, valid empty clients and topology, epoch/PID and newer-event fences, and timeout cleanup logic. It is not a real Win32 pipe, Qt event timer, mounted Qt WM projection, or media backend test.

The startup display fixture runs the Rust observation and attachment methods with synthetic enumeration records. The discovery fixture runs both incomplete-discovery paths and the production timer callback with a manually fired single-shot timer, not real CCD or hotplug. The Qt fade case samples an opaque white patch and a transparent patch over the black backing at halfway progress in both directions.

On Windows, also run from `aetherwm`:

```powershell
cargo test --locked -p komorebi --lib hypr::ipc::tests
```

See [the setup and signed-in trial](../../docs/windows-workspace-appearance.md).
