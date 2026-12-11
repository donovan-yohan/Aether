#!/usr/bin/env python3
"""Run the shipping Hypr IPC and workspace selection arms with two fake displays."""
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
routing = take(ipc, 'pub const IDS_PER_MONITOR', 'pub fn workspace_id') + take(
    ipc, 'pub fn workspace_of(', '// -----'
) + take(
    ipc, 'pub(super) fn cross_monitor_workspace_message', '#[cfg(test)]'
).replace('pub(super) ', '')
relative = take(cmd, '            SocketMessage::FocusWorkspaceNumber(workspace_idx) => {',
                '            SocketMessage::FocusWorkspaceNumbers(')
absolute = take(cmd, '            SocketMessage::FocusMonitorWorkspaceNumber(monitor_idx, workspace_idx) => {',
                '            SocketMessage::FocusNamedWorkspace(')

fixture = r'''
use std::sync::{Arc, Mutex};
mod core {
    #[derive(Debug, PartialEq, Eq)]
    pub enum SocketMessage {
        FocusWorkspaceNumber(usize),
        FocusMonitorWorkspaceNumber(usize, usize),
        MoveContainerToMonitorWorkspaceNumber(usize, usize),
        SendContainerToMonitorWorkspaceNumber(usize, usize),
    }
}
use core::SocketMessage;

struct Monitor { selected: usize, empty: bool }
impl Monitor {
    fn focused_workspace(&self) -> Option<&Self> { Some(self) }
    fn is_empty(&self) -> bool { self.empty }
}
struct WindowManager { focused: usize, pointer: usize, monitors: [Monitor; 2] }
impl WindowManager {
    fn new(focused: usize, pointer: usize, empty: bool) -> Self {
        let mut monitors = [Monitor{selected: 0, empty: false}, Monitor{selected: 0, empty: false}];
        monitors[pointer].empty = empty;
        Self { focused, pointer, monitors }
    }
    fn monitor_idx_from_current_pos(&self) -> Option<usize> { Some(self.pointer) }
    fn focused_monitor_idx(&self) -> usize { self.focused }
    fn focused_workspace_idx(&self) -> Option<usize> { Some(self.monitors[self.focused].selected) }
    fn monitors(&self) -> &[Monitor] { &self.monitors }
    fn focus_monitor(&mut self, index: usize) -> Result<(), ()> {
        if index >= self.monitors.len() { return Err(()); }
        self.focused = index;
        Ok(())
    }
    fn focus_workspace(&mut self, index: usize) -> Result<(), ()> {
        self.monitors[self.focused].selected = index;
        Ok(())
    }
    fn run(&mut self, msg: SocketMessage) -> Result<(), ()> {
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
    pub fn run_command(owner: &Arc<Mutex<WindowManager>>, msg: SocketMessage) -> Result<(), ()> {
        owner.lock().unwrap().run(msg)
    }
}
mod binds {
    use super::*;
    pub fn run(owner: &Arc<Mutex<WindowManager>>, dispatcher: &str, arg: &str) {
        if dispatcher == "workspace" && let Ok(n) = arg.parse::<usize>() && (1..=10).contains(&n) {
            process_command::run_command(owner, SocketMessage::FocusWorkspaceNumber(n - 1)).unwrap();
        }
    }
}

fn select(focused: usize, pointer: usize, empty: bool, request: &str) -> (usize, [usize; 2]) {
    let owner = Arc::new(Mutex::new(WindowManager::new(focused, pointer, empty)));
    run_dispatch(&owner, "workspace", request);
    let wm = owner.lock().unwrap();
    (wm.focused, [wm.monitors[0].selected, wm.monitors[1].selected])
}

#[test]
fn first_display_selection_does_not_touch_the_focused_peer() {
    for empty in [false, true] {
        assert_eq!(select(1, 0, empty, "id:2"), (0, [1, 0]));
    }
}

#[test]
fn peer_selection_does_not_touch_the_first_display() {
    assert_eq!(select(0, 1, false, "id:15"), (1, [0, 4]));
}

#[test]
fn selecting_an_already_shown_tile_focuses_only_its_display() {
    assert_eq!(select(1, 0, false, "id:1"), (0, [0, 0]));
}

#[test]
fn a_missing_display_or_invalid_id_does_not_change_any_selection() {
    for bad in ["id:0", "id:-1", "id:", "id:21", "id:2,15", "id:2147483648"] {
        assert_eq!(select(1, 0, false, bad), (1, [0, 0]), "{bad}");
    }
}

#[test]
fn existing_numeric_protocol_keeps_relative_and_legacy_absolute_routes() {
    assert_eq!(select(1, 0, false, "2"), (1, [0, 1]));
    assert_eq!(select(1, 0, true, "2"), (0, [1, 0]));
    assert_eq!(select(0, 1, false, "15"), (1, [0, 4]));
}
'''.replace('RELATIVE', relative).replace('ABSOLUTE', absolute)
routing = 'mod hypr {\nuse super::*;\n' + routing.replace('pub fn run_dispatch', 'pub(super) fn run_dispatch') + '\n}\nuse hypr::run_dispatch;'
with tempfile.TemporaryDirectory(prefix='aether-workspace-panel-') as tmp:
    source = Path(tmp) / 'panel_workspace.rs'
    output = Path(tmp) / 'panel_workspace'
    source.write_text(fixture + routing)
    subprocess.run(['rustc', '--edition=2024', '--test', str(source), '-o', str(output)], check=True, timeout=30)
    subprocess.run([str(output)], check=True, timeout=10)
