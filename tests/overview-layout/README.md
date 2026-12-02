# Overview layout edits

For thumbnail picking, run `python3 tests/overview-layout/source-pick-host.py` with `rustc` on `PATH`. It records the destinations submitted by the production projection and replays presses and releases against those bounds, including fractional scale, zoom, topmost occlusion and negative monitor origins. This checks input geometry, not native DWM rendering or physical Alt delivery.

From the repository root, run `python3 tests/overview-layout/run-host.py` with Cargo on `PATH` and the workspace dependencies cached. The fixture compiles the production keyboard hook, painted-card selector, workspace-incarnation resolver, edit consumer, and geometry planner against the real default layout algorithms. It verifies that an overview-owned press cannot dispatch on release or repeat after close or reopen, including lone modifier release bindings. It substitutes Win32 effects, so zero placement requests is a host assertion, not a physical HWND observation.

The Windows crate also has `overview::edit_tests`, including a hidden-HWND test for unchanged native geometry and foreground during an exact-route edit. `cargo check --locked --target x86_64-pc-windows-msvc -p komorebi -p komorebic --tests` from `aetherwm/` only type-checks it. Run native tests separately on an authorized Windows fixture host with a short private `TEMP`/`TMP` directory. Physical key delivery, DWM rendering, and live multi-display behavior are separate checks.

When changing the overview input or workspace layout declarations, also run the retained `dynamic-numbered-workspaces`, `overview-motion`, `desktop-reveal/run-input-event-host.py`, and `launcher-workspace/reservation-host.py` host fixtures. Keep their behavioral assertions unchanged when adapting the extraction boundaries.
