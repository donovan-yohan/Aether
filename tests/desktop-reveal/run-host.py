"""Exercise the shipping dispatcher and desktop-reveal policy without Windows."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

root = Path(os.environ.get("AETHER_PROBE_SOURCE", Path(__file__).resolve().parents[2])) / "aetherwm/komorebi/src"
rustc = shutil.which("rustc") or str(Path.home() / ".cargo/bin/rustc")


def run(source, *args):
    with tempfile.TemporaryDirectory(prefix="desktop-reveal-") as tmp:
        main = Path(tmp) / "main.rs"
        binary = Path(tmp) / ("test.exe" if os.name == "nt" else "test")
        main.write_text(source, encoding="utf-8")
        subprocess.run([rustc, "--edition=2024", str(main), "-o", str(binary), *args], check=True)
        case = sys.argv[1:] if "--test" in args else []
        subprocess.run([str(binary), "--nocapture", "--test-threads=1", *case], check=True, timeout=15)


literal = lambda path: json.dumps(str(path), ensure_ascii=False)
# The mapped command is tested through the actual translate() body. External
# serde is needed only by Action's test/dedup equality, not by translation.
dispatch = (root / "hypr/dispatch.rs").read_text(encoding="utf-8")
hypr = (root / "hypr/mod.rs").read_text(encoding="utf-8")
ipc = (root / "hypr/ipc.rs").read_text(encoding="utf-8")
slot_check = ""
if "super::check_numbered_workspace_slot" in dispatch:
    slot_check = hypr[hypr.index("pub(crate) fn check_numbered_workspace_slot"):
                      hypr.index("\n}\n", hypr.index("pub(crate) fn check_numbered_workspace_slot")) + 2]
    slot_check = slot_check.replace("color_eyre::Result", "Result").replace("color_eyre::eyre::bail!", "bail!")
ipc_capacity = next(line for line in ipc.splitlines() if line.startswith("pub const IDS_PER_MONITOR:"))
start = dispatch.index("// SocketMessage has no PartialEq")
stop = dispatch.index("fn direction(", start)
dispatch = dispatch[dispatch.index("use crate::core::Axis;"):start] + dispatch[stop:dispatch.index("#[cfg(test)]")]
run('''
mod core {
    #[derive(Debug, Clone, Copy)] pub enum Axis { Horizontal, Vertical, HorizontalAndVertical }
    #[derive(Debug, Clone, Copy)] pub enum Sizing { Increase, Decrease }
    #[derive(Debug, Clone, Copy)] pub enum CycleDirection { Previous, Next }
    #[derive(Debug, Clone, Copy)] pub enum OperationDirection { Left, Right, Up, Down }
    #[derive(Debug, Clone, Copy)] pub enum DefaultLayout { BSP, VerticalStack, Scrolling, Columns, Rows, Grid }
    #[derive(Debug, Clone)] pub enum SocketMessage {
        FocusNamedWorkspace(String), MoveContainerToNamedWorkspace(String), SendContainerToNamedWorkspace(String),
        FocusLastWorkspace, MoveContainerToLastWorkspace, SendContainerToLastWorkspace,
        CycleFocusEmptyWorkspace(CycleDirection), FocusWorkspaceNumber(usize), MoveContainerToWorkspaceNumber(usize),
        SendContainerToWorkspaceNumber(usize), CycleFocusWorkspace(CycleDirection), CycleMoveContainerToWorkspace(CycleDirection),
        CycleSendContainerToWorkspace(CycleDirection), ResizeDelta(i32), ResizeWindowAxis(Axis, Sizing), Close,
        ToggleFloat, ToggleMonocle, ToggleMaximize, FocusWindow(OperationDirection), MoveWindow(OperationDirection),
        CycleMoveContainerToMonitor(CycleDirection), MoveContainerToMonitorNumber(usize), CycleFocusWindow(CycleDirection),
        CycleMoveWindow(CycleDirection), CycleFocusMonitor(CycleDirection), FocusMonitorNumber(usize),
        CycleMoveWorkspaceToMonitor(CycleDirection), MoveWorkspaceToMonitorNumber(usize), FlipLayout(Axis), Promote,
        ToggleOverview, ChangeLayout(DefaultLayout), Stop, Retile, Minimize, ToggleDesktop,
        CycleScrollingLayoutColumns, ScrollingLayoutColumns(std::num::NonZeroUsize),
    }
}
mod hypr {
    fn numbered_workspaces() -> bool { false }
    mod ipc { ''' + ipc_capacity + ''' }
    macro_rules! bail { ($($t:tt)*) => { return Err(()) }; }
    type Result<T> = std::result::Result<T, ()>;
''' + slot_check + '''
    pub(super) mod dispatch {
''' + dispatch + '''
    }
}
fn main() {
    use hypr::dispatch::{translate, Action};
    assert!(matches!(translate("toggledesktop", ""), Action::Wm(commands)
        if matches!(commands.as_slice(), [core::SocketMessage::ToggleDesktop])), "toggledesktop did not dispatch one WM command");
    assert!(matches!(translate("toggledesktop", "unexpected"), Action::Unsupported(_)));
}
''', "-Awarnings")
reveal = (root / "desktop_reveal.rs").read_text(encoding="utf-8")
routing_modules = f'''
#[path = {literal(root / "modifier_drag_route.rs")}] mod modifier_drag_route;
#[path = {literal(root / "desktop_foreground.rs")}] mod desktop_foreground;
mod desktop_reveal {{
{reveal}
pub(super) fn reset_opt_in_for_fixture() {{
    OBSERVE_INPUT.store(false, Ordering::Release);
    MANAGED_PRESENTATION.store(false, Ordering::Release);
}}
}}
#[path = {literal(root / "desktop_settlement.rs")}] mod desktop_settlement;
'''
wm = (root / "window_manager.rs").read_text(encoding="utf-8")
wm_policy = wm[wm.index("    pub(crate) fn clear_desktop_reveal"):wm.index("    pub fn monitor_idx_from_window")]
monitor = (root / "monitor.rs").read_text(encoding="utf-8")
monitor_focus = monitor[monitor.index("    pub fn focus_workspace("):monitor.index("\n}\n\n#[cfg(test)]", monitor.index("    pub fn update_focused_workspace("))]
fixture = Path(__file__).with_name("wm-fixture.rs").read_text(encoding="utf-8")
fixture = fixture.replace("/* WORKSPACE_SLOT_CHECK */", slot_check.replace("-> Result<()>", "-> super::eyre::Result<()>").replace("bail!", "slot_bail!"))
fixture = fixture.replace("/* WM_POLICY */", wm_policy.replace("    #[tracing::instrument(skip(self))]\n", ""))
fixture = fixture.replace("/* MONITOR_FOCUS */", monitor_focus)
commands = (root / "process_command.rs").read_text(encoding="utf-8")
public_command = commands[commands.index("    pub fn process_command("):
                          commands.index("    /// Only for a rule whose source selection")]
raw_start = commands.index("            SocketMessage::ToggleDesktop => {")
raw_arm = commands[raw_start:commands.index("            SocketMessage::", raw_start + 1)]
# This fixture ends at the desktop policy: its command facade does not
# build a subscriber completion. Map only the extracted no-work result.
if "fn prepare_command(" in commands:
    assert raw_arm.count("return Ok(None);") == 1
    raw_arm = raw_arm.replace("return Ok(None);", "return Ok(());", 1)
fixture = fixture.replace("/* PUBLIC_COMMAND */", public_command).replace("/* RAW_TOGGLE_ARM */", raw_arm)
events = (root / "process_event.rs").read_text(encoding="utf-8")
settled_start = events.index("        if let WindowManagerEvent::DesktopRevealSettled")
settled_stop = events.index("        let mut modifier_drag_completion", settled_start)
fixture = fixture.replace("/* SETTLED_EVENT */", events[settled_start:settled_stop])
launch = (root / "hypr/launch_workspace.rs").read_text(encoding="utf-8")
reserve = launch[launch.index("pub(crate) fn reserves_for_launcher("):launch.index("fn pid_of(")]
fixture = fixture.replace("/* LAUNCHER_RESERVATION */", reserve)
run(routing_modules + fixture, "--test", "-Awarnings")
