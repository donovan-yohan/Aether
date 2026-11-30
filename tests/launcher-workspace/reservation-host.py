#!/usr/bin/env python3
"""Run the shipping reservation/load/release routes with held native effects, without Windows."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


args = argparse.ArgumentParser(description=__doc__)
args.add_argument('--source', type=Path, default=Path(__file__).resolve().parents[2])
root = args.parse_args().source.resolve() / 'aetherwm/komorebi/src'


def cut(path, start, end):
    text = (root / path).read_text()
    left = text.index(start)
    right = text.index(end, left + len(start))
    return text[left:right].rstrip()


launcher = 'hypr/launch_workspace.rs'
launcher_text = (root / launcher).read_text()
reservation_start = '#[derive(Clone, Copy, PartialEq, Eq)]\nstruct ForegroundWitness' if 'struct ForegroundWitness' in launcher_text else 'fn reserve('
fixture = Path(__file__).with_name('reservation-fixture.rs').read_text()
sections = {
    'POLICY_PATH': json.dumps(str(root / 'hypr/launch_workspace_policy.rs')),
    'IDENTITY_PATH': json.dumps(str(root / 'modifier_drag_route.rs')),
    'LOCATION_CODE': cut(launcher, 'fn location(', 'fn reply('),
    'RESERVATION_CODE': cut(launcher, reservation_start, 'fn placed_window('),
    'RELEASE_CODE': cut(launcher, '    let released = receive_line(', '    drop(custody);'),
    'MANAGER_MONITOR': cut('window_manager.rs', '    pub fn focus_monitor(', '    pub fn monitor_idx_from_window('),
    'MANAGER_WORKSPACE': cut('window_manager.rs', '    pub fn focus_workspace(', '    #[tracing::instrument(skip(self))]\n    pub fn monitor_workspace_index_by_name('),
    'MONITOR_LOAD': cut('monitor.rs', '    pub fn load_focused_workspace(', '    /// Updates the `globals` field of all workspaces'),
    'MONITOR_FOCUS': cut('monitor.rs', '    pub fn focus_workspace(', '    pub fn update_focused_workspace('),
    'WORKSPACE_RESTORE': cut('workspace.rs', '    pub fn restore(', '    pub fn update('),
}
for marker, code in sections.items():
    assert fixture.count(marker) == 1, marker
    fixture = fixture.replace(marker, code)

with tempfile.TemporaryDirectory(prefix='launcher-reservation-') as tmp:
    source = Path(tmp) / 'fixture.rs'
    binary = Path(tmp) / ('reservation.exe' if os.name == 'nt' else 'reservation')
    source.write_text(fixture)
    compiler = os.environ.get('RUSTC') or shutil.which('rustc')
    rustc = [compiler] if compiler else ['rustup', 'run', 'stable', 'rustc']
    subprocess.run([*rustc, '--edition=2024', '--test', str(source), '-o', str(binary)], check=True, timeout=30)
    subprocess.run([str(binary), '--nocapture', '--test-threads=1', 'schedule::'], check=True, timeout=20)
