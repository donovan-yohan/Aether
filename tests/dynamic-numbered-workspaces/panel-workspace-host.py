#!/usr/bin/env python3
"""Exercise production Hypr panel routing and Canvas retirement with a portable WM facade."""
from pathlib import Path
import os
import subprocess
import tempfile

root = Path(os.environ.get('AETHER_PROBE_SOURCE', Path(__file__).resolve().parents[2]))
src = root / 'aetherwm/komorebi/src'


def take(text, left, right):
    start = text.index(left)
    return text[start:text.index(right, start + len(left))]


ipc = (src / 'hypr/ipc.rs').read_text()
cmd = (src / 'process_command.rs').read_text()
special = (src / 'hypr/special.rs').read_text()
routing = take(ipc, 'pub const IDS_PER_MONITOR', '// -----') + take(
    ipc, 'fn panel_workspace_monitor(', 'pub fn run_dispatch('
) + take(ipc, 'pub fn run_dispatch(', '\n}') + '\n}'
relative = take(cmd, '            SocketMessage::FocusWorkspaceNumber(workspace_idx) => {',
                '            SocketMessage::FocusWorkspaceNumbers(')
absolute = take(cmd, '            SocketMessage::FocusMonitorWorkspaceNumber(monitor_idx, workspace_idx) => {',
                '            SocketMessage::FocusNamedWorkspace(')
runner = take(cmd, 'static COMMAND_SEQUENCE:', '#[derive(Debug, PartialEq)]\nstruct LifecycleTarget') + take(
    cmd, 'pub fn run_command(', 'pub fn read_commands_tcp('
)
canvas = take(special, 'pub fn canvas_leave(', '/// tells the shells') + take(
    special, 'pub(super) fn canvas_leave_for_workspace', 'fn canvas_release('
)

fixture = r'''
extern crate self as color_eyre;
extern crate self as tracing;
#[macro_export] macro_rules! eyre { ($s:literal) => { $s.to_owned() } }
#[macro_export] macro_rules! bail { ($s:literal) => { return Err($s.to_owned()) } }
#[macro_export] macro_rules! warn { ($($token:tt)*) => {} }
#[macro_export] macro_rules! info { ($($token:tt)*) => {} }
pub mod eyre {
    pub use crate::{bail, eyre};
    pub type Result<T> = std::result::Result<T, String>;
}
pub use eyre::Result;
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

struct Mutex<T>(StdMutex<T>);
impl<T> Mutex<T> {
    const fn new(value: T) -> Self { Self(StdMutex::new(value)) }
    fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
    fn try_lock_for(&self, _duration: Duration) -> Option<MutexGuard<'_, T>> { self.0.try_lock().ok() }
}
mod core {
    #[derive(Debug, PartialEq, Eq)]
    pub enum SocketMessage {
        FocusWorkspaceNumber(usize),
        FocusWorkspaceNumbers(usize),
        FocusMonitorWorkspaceNumber(usize, usize),
        FocusNamedWorkspace(String),
        MoveContainerToMonitorWorkspaceNumber(usize, usize),
        SendContainerToMonitorWorkspaceNumber(usize, usize),
        State, GlobalState, Query(usize), TogglePause, Stop,
    }
}
use core::SocketMessage;

struct Monitor { device_id: String, selected: usize, empty: bool, ring: Vec<()> }
impl Monitor {
    fn focused_workspace(&self) -> Option<&Self> { Some(self) }
    fn focused_workspace_idx(&self) -> usize { self.selected }
    fn is_empty(&self) -> bool { self.empty }
    fn workspaces(&self) -> &[()] { &self.ring }
}
struct WindowManager {
    focused: usize, pointer: usize, monitors: Vec<Monitor>, is_paused: bool,
    effects: Vec<&'static str>, swap_on_canvas_leave: bool,
}
impl WindowManager {
    fn new(focused: usize, pointer: usize, empty: bool) -> Self {
        let mut monitors = vec![
            Monitor { device_id: "LG-fixture".into(), selected: 0, empty: false, ring: vec![(); 11] },
            Monitor { device_id: "XP-fixture".into(), selected: 0, empty: false, ring: vec![(); 1] },
        ];
        monitors[pointer].empty = empty;
        Self { focused, pointer, monitors, is_paused: false, effects: vec![], swap_on_canvas_leave: false }
    }
    fn monitor_idx_from_current_pos(&self) -> Option<usize> { Some(self.pointer) }
    fn focused_monitor_idx(&self) -> usize { self.focused }
    fn focused_monitor(&self) -> Option<&Monitor> { self.monitors.get(self.focused) }
    fn focused_workspace_idx(&self) -> Option<usize> { self.focused_monitor().map(|m| m.selected) }
    fn monitors(&self) -> &[Monitor] { &self.monitors }
    fn focus_monitor(&mut self, index: usize) -> eyre::Result<()> {
        if index >= self.monitors.len() { return Err("invalid monitor".into()); }
        self.effects.push("monitor");
        self.focused = index;
        Ok(())
    }
    fn focus_workspace(&mut self, index: usize) -> eyre::Result<()> {
        self.effects.push("workspace");
        self.monitors[self.focused].selected = index;
        Ok(())
    }
    fn process_command_from(&mut self, msg: SocketMessage, _reply: impl std::io::Write,
        selected: Option<isize>, revision: Option<u64>, target: Option<()>) -> eyre::Result<()> {
        assert_eq!((selected, revision, target), (None, None, None));
        match msg {
            RELATIVE
            ABSOLUTE
            other => panic!("unexpected message: {other:?}"),
        }
        Ok(())
    }
}
mod process_command {
    use super::*;
    fn admit_lifecycle_command(_: &mut WindowManager, message: &SocketMessage) -> Result<Option<()>> {
        match message {
            SocketMessage::FocusWorkspaceNumber(..) | SocketMessage::FocusMonitorWorkspaceNumber(..) => Ok(None),
            _ => unreachable!("unexpected panel command: {message:?}"),
        }
    }
    RUNNER
}
mod hypr {
    use super::*;
    pub fn numbered_workspaces() -> bool { NUMBERED.with(|n| n.get()) }
    pub fn reload(_: &Arc<Mutex<WindowManager>>) -> color_eyre::Result<()> { unreachable!() }
    mod ipc { use super::*; ROUTING }
    #[cfg(test)]
    pub fn public_id(monitor: usize, slot: usize) -> i64 { ipc::workspace_id(monitor, slot) }
    pub use ipc::run_dispatch;
    mod special {
        use super::*;
        struct Canvas { hwnds: Vec<isize>, shown: bool, back: Option<usize>, at: Option<(usize, usize)>, visit: u64 }
        // Canvas cases are serialized by the runner and explicitly seed their starting state.
        static CANVAS_TRANSITION: Mutex<()> = Mutex::new(());
        static CANVAS: Mutex<Canvas> = Mutex::new(Canvas { hwnds: vec![], shown: false, back: None, at: None, visit: 0 });
        fn signal(_canvas: &mut Canvas, _shown: bool) {}
        fn slide(wm: &Arc<Mutex<WindowManager>>, _hwnds: Vec<isize>, _into: bool, _forward: bool) {
            let mut manager = wm.try_lock_for(Duration::ZERO).expect("slide must not hold WM lock");
            manager.effects.push("canvas");
            if manager.swap_on_canvas_leave { manager.monitors.swap(0, 1); }
        }
        fn canvas_announce(_wm: &Arc<Mutex<WindowManager>>) {}
        pub fn show() {
            *CANVAS.lock() = Canvas { hwnds: vec![1], shown: true, back: Some(3), at: Some((1, 0)), visit: 1 };
        }
        pub fn shown() -> bool {
            let canvas = CANVAS.lock();
            canvas.shown && canvas.back == Some(3) && canvas.at == Some((1, 0))
        }
        CANVAS_IMPL
    }
    pub use special::{show, shown};
    mod binds {
        use super::*;
        pub fn run(owner: &Arc<Mutex<WindowManager>>, dispatcher: &str, arg: &str) {
            if dispatcher == "workspace" {
                super::special::canvas_leave(owner, false);
                if let Ok(n) = arg.parse::<usize>() && (1..=10).contains(&n) {
                    process_command::run_command(owner, SocketMessage::FocusWorkspaceNumber(n - 1)).unwrap();
                }
            }
        }
    }
}
thread_local! { static NUMBERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

fn select(focused: usize, pointer: usize, empty: bool, request: &str) -> (usize, [usize; 2]) {
    let owner = Arc::new(Mutex::new(WindowManager::new(focused, pointer, empty)));
    hypr::run_dispatch(&owner, "workspace", request).unwrap();
    let wm = owner.lock();
    (wm.focused, [wm.monitors[0].selected, wm.monitors[1].selected])
}

#[test]
fn first_display_selection_does_not_touch_the_focused_peer() {
    for empty in [false, true] {
        assert_eq!(select(1, 0, empty, "panel:LG-fixture:2"), (0, [1, 0]));
    }
    assert_eq!(select(1, 0, false, "panel:LG-fixture:1"), (0, [0, 0]));
}

#[test]
fn six_dot_peer_targets_local_slots_one_and_six() {
    NUMBERED.set(true);
    assert_eq!(select(0, 1, false, "panel:XP-fixture:1"), (1, [0, 0]));
    assert_eq!(select(0, 1, false, "panel:XP-fixture:6"), (1, [0, 5]));
}

#[test]
fn active_lg_legacy_slot_eleven_and_xp_slot_one_share_an_id_not_a_target() {
    assert_eq!([hypr::public_id(0, 10), hypr::public_id(1, 0)], [11, 11]);
    let owner = Arc::new(Mutex::new(WindowManager::new(1, 0, false)));
    owner.lock().monitors[0].selected = 10;
    for (target, focus) in [("panel:LG-fixture:11", 0), ("panel:XP-fixture:1", 1)] {
        hypr::run_dispatch(&owner, "workspace", target).unwrap();
        let wm = owner.lock();
        assert_eq!((wm.focused, wm.monitors[0].selected, wm.monitors[1].selected), (focus, 10, 0));
    }
}

#[test]
fn valid_absolute_request_dismisses_canvas_on_peer_before_selection() {
    hypr::show();
    let owner = Arc::new(Mutex::new(WindowManager::new(1, 0, false)));
    hypr::run_dispatch(&owner, "workspace", "panel:LG-fixture:2").unwrap();
    assert!(!hypr::shown());
    assert_eq!(owner.lock().effects, ["canvas", "monitor", "workspace"]);
}

#[test]
fn invalid_disconnected_ambiguous_and_paused_routes_do_not_touch_canvas_or_focus() {
    hypr::show();
    let owner = Arc::new(Mutex::new(WindowManager::new(1, 0, false)));
    for request in ["panel:", "panel:disconnected:2", "panel:LG-fixture:0", "panel:LG-fixture:-1",
                    "panel:LG-fixture:12", "panel:XP-fixture:11", "panel:XP-fixture:2:extra"] {
        assert!(hypr::run_dispatch(&owner, "workspace", request).is_err(), "{request}");
    }
    NUMBERED.set(true);
    assert!(hypr::run_dispatch(&owner, "workspace", "panel:LG-fixture:11").is_err());
    owner.lock().monitors[0].device_id = "xp-fixture".into();
    assert!(hypr::run_dispatch(&owner, "workspace", "panel:XP-fixture:1").is_err());
    owner.lock().is_paused = true;
    owner.lock().monitors[0].device_id = "LG-fixture".into();
    assert!(hypr::run_dispatch(&owner, "workspace", "panel:LG-fixture:2").is_err());
    assert!(hypr::shown());
    let wm = owner.lock();
    assert!(wm.effects.is_empty());
    assert_eq!((wm.focused, wm.monitors[0].selected, wm.monitors[1].selected), (1, 0, 0));
    drop(wm);
    // Leave the shared Canvas fixture clear before the next test.
    owner.lock().is_paused = false;
    hypr::run_dispatch(&owner, "workspace", "panel:LG-fixture:2").unwrap();
}

#[test]
fn refuses_to_focus_reordered_display_after_canvas_cleanup() {
    hypr::show();
    let owner = Arc::new(Mutex::new(WindowManager::new(1, 0, false)));
    owner.lock().swap_on_canvas_leave = true;
    assert!(hypr::run_dispatch(&owner, "workspace", "panel:LG-fixture:2").is_err());
    assert_eq!(owner.lock().effects, ["canvas"]);
}

#[test]
fn existing_numeric_protocol_keeps_relative_and_legacy_absolute_routes() {
    assert_eq!(select(1, 0, false, "2"), (1, [0, 1]));
    assert_eq!(select(1, 0, true, "2"), (0, [1, 0]));
    assert_eq!(select(0, 1, false, "15"), (1, [0, 4]));
}
'''
for marker, code in [('RELATIVE', relative), ('ABSOLUTE', absolute), ('RUNNER', runner),
                     ('ROUTING', routing), ('CANVAS_IMPL', canvas)]:
    fixture = fixture.replace(marker, code)

with tempfile.TemporaryDirectory(prefix='aether-workspace-panel-') as tmp:
    source = Path(tmp) / 'panel_workspace.rs'
    output = Path(tmp) / 'panel_workspace'
    source.write_text(fixture)
    subprocess.run(['rustc', '--edition=2024', '--test', str(source), '-o', str(output)], check=True, timeout=30)
    subprocess.run([str(output), '--test-threads=1'], check=True, timeout=10)
