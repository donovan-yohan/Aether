#!/usr/bin/env python3
"""Replay selection from overview close through the WM consumer and workspace restore."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--baseline', metavar='REV')
args = parser.parse_args()


def source(name):
    path = 'aetherwm/komorebi/src/' + name + '.rs'
    if args.baseline:
        return subprocess.check_output(['git', 'show', f'{args.baseline}:{path}'], cwd=ROOT).decode()
    return (ROOT / path).read_text(encoding='utf-8')


def item(text, name, indent=''):
    match = re.search(rf'^{indent}(?:pub(?:\(crate\))? )?fn {name}\(.*?^{indent}}}', text, re.M | re.S)
    assert match, name
    return match[0]


def span(text, left, right):
    begin = text.index(left)
    return text[begin:text.index(right, begin + len(left))]


ov, cmd, manager, monitor, ws = map(source, ('overview', 'process_command', 'window_manager', 'monitor', 'workspace'))
park = source('park')
old = 'fn select_numbered_workspace(' in ov
run = item(ov, 'run')
parts = {
    'CANCEL_MESSAGE': (span(ov, '        WM_CLOSE | WM_DISPLAYCHANGE | WM_DESTROY =>', '        WM_LBUTTONDOWN =>')
                       if 'WM_CLOSE | WM_DISPLAYCHANGE | WM_DESTROY =>' in ov else ''),
    'CLOSE': span(run, '// A rejected selection' if '// A rejected selection' in run else '// switch underneath the overlay',
                  '        for screen in screens.drain(..)'),
    'GUARDS': ''.join(item(ov, n) for n in ('owns_foreground', 'restore_if_owned', 'handoff_if', 'selection_cancelled', 'switch_overview_workspace') if f'fn {n}(' in ov),
    'DIRECT_LAYOUT': item(ws, 'update_after_overview_selection', '    ') if 'fn update_after_overview_selection(' in ws else '',
    'SELECT': item(ov, 'select_numbered_workspace' if old else 'select_workspace'),
    'MONITOR_LOAD': span(monitor, '    pub fn load_focused_workspace(', '    /// Updates the `globals`'),
    'MAXIMIZED_LAYOUT': span(ws, 'else if let Some(window) = &mut self.maximized_window {\n                window.maximize();', ' else if !self.containers().is_empty()').replace('self.maximized_window', 'space.maximized_window'),
    'PARK_TYPES': span(park, 'const PARK_X:', 'lazy_static!'),
    'PARK': ''.join(item(park, n) for n in ('is_parked', 'park', 'reserve_park_owned', 'reserve_park_for_current', 'unpark', 'unpark_with_mode', 'reserve_unpark_for_owner', 'prepare_restore', 'finish_restore', 'offscreen')),
    'WS_HIDE': item(ws, 'hide', '    '),
    'CONTAINER_HIDE': item(source('container'), 'hide', '    '),
    'MEMBERS': item(ws, 'member_windows', '    '),
    'RESTORE': span(ws, '    pub fn restore(', '    pub(crate) fn layout_area('),
    'WINDOW_FOCUS': item(source('window'), 'focus', '    '),
    'OLD_COMMAND': span(cmd, '            SocketMessage::FocusMonitorWorkspaceNumber(monitor_idx, workspace_idx) =>', '            SocketMessage::FocusNamedWorkspace'),
    'EMPTY_ACTIVATION': span(item(manager, 'update_focused_workspace', '    '),
                             '            if self.focused_workspace()?.is_empty()',
                             '            // if we passed false for follow_focus'),
    'WM_SWITCH': item(manager, 'focus_workspace', '    ') + item(manager, 'load_selected_workspace', '    '),
    'SOCKET_CONSUMER': span(item(cmd, 'read_commands_uds'), '        match wm.try_lock_for', '\n    }\n'),
}
fixture = (HERE / 'selection-fixture.rs').read_text(encoding='utf-8')
if not old:
    fixture = fixture.replace('numbered_selection', 'selection')
for name, part in parts.items():
    marker = '/*' + name + '*/'
    assert fixture.count(marker) == 1, name
    fixture = fixture.replace(marker, part)
with tempfile.TemporaryDirectory(prefix='overview-selection-') as td:
    src = Path(td) / 'test.rs'
    exe = Path(td) / 'selection'
    src.write_text(fixture, encoding='utf-8')
    subprocess.run(['rustc', '--edition=2024', '--test', *(['--cfg', 'old_selection'] if old else []),
                    *(['--cfg', 'direct_layout'] if parts['DIRECT_LAYOUT'] else []),
                    *(['--cfg', 'snapshot_owner'] if 'Some((window.hwnd, window.owner))' in ov else []), str(src), '-o', str(exe)], check=True)
    subprocess.run([str(exe), '--test-threads=1'], check=True, timeout=20)
