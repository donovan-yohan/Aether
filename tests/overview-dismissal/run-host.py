#!/usr/bin/env python3
"""Exercise the native overview's actual open/close transactions without using the desktop."""
import argparse
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = 'aetherwm/komorebi/src/overview.rs'
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--baseline', metavar='GIT_REV', help='replay the same assertions on an earlier tree')
args = parser.parse_args()
native = (subprocess.check_output(['git', 'show', f'{args.baseline}:{SOURCE}'], cwd=ROOT).decode()
          if args.baseline else (ROOT / SOURCE).read_text(encoding='utf-8'))


def function(name):
    match = re.search(rf'^fn {name}\b.*?^}}', native, re.M | re.S)
    assert match, name
    return match[0]


run = function('run')
# Substitute only the unrelated message arms and the native/WM collaborators. Keep production
# authority capture, guarded show, entry animation, selection, handoff and retirement order.
entry = run[run.index('let previous ='):run.index('let mut screens:')]
capture = 'let return_to = foreground_identity();'
if capture in native:
    # Capture belongs to the caller, before snapshot creation or the worker queue.
    match = re.search(r'(?ms)^pub fn toggle\b.*?^}', native)
    assert match is not None
    toggle = match[0]
    assert toggle.index(capture) < toggle.index('snapshot(wm)') < toggle.index('Job::Toggle(snapshot, return_to)')
    entry = capture + entry
opening = run[run.index('// show at e = 0'):run.index('// wait for a choice')]
close = run[run.rindex('EDIT_SURFACE.lock().ready = false;'):run.index('// toggles which came in')]
cb = native[native.index('extern "system" fn callback('):native.index('        WM_MOUSEMOVE =>')]
cb += native[native.index('        WM_LBUTTONUP =>'):native.index('        WM_MOUSEWHEEL =>')]
cb += '        _ => LRESULT(0),\n    }\n}'
helpers = '\n'.join(function(n) for n in ('retire_capture', 'clear_capture', 'foreground_identity', 'owns_foreground', 'restore_if_owned', 'handoff_if', 'selection_cancelled')
                    if f'fn {n}(' in native)
destroy = native[native.index('    fn destroy(self) {'):].split('\n    }', 1)[0]
start = destroy.find('        EDIT_SURFACE.lock()')
retire = destroy[start if start >= 0 else destroy.rindex('        unsafe {'):]
assert 'DestroyWindow(' in retire
program = Path(__file__).with_name('fixture.rs').read_text(encoding='utf-8')
if 'fn select_workspace(' in native:
    program = program.replace('numbered_selection:', 'selection:')
for name, value in [('ENTRY', entry), ('OPEN', opening), ('CLOSE', close), ('CB', cb), ('HELPERS', helpers), ('RETIRE', retire),
                    ('SELECT_ARGS', ', _: &[Screen]' if 'fn select_numbered_workspace(' in native and 'screens: &[Screen]' in function('select_numbered_workspace') else '')]:
    token = f'/*{name}*/'
    assert program.count(token) == 1, token
    program = program.replace(token, value)

with tempfile.TemporaryDirectory(prefix='overview-dismissal-') as d:
    source = Path(d) / 'host.rs'
    exe = source.with_suffix('')
    source.write_text(program, encoding='utf-8')
    subprocess.run(['rustc', '--edition=2024', '--test', *(['--cfg', 'guarded_selection'] if 'fn select_workspace(' in native else []),
                    *(['--cfg', 'snapshot_owner'] if 'Some((window.hwnd, window.owner))' in native else []), str(source), '-o', str(exe)], check=True)
    subprocess.run([str(exe), '--test-threads=1'], check=True)

if not args.baseline or 'fn select_workspace(' in native:
    subprocess.run([sys.executable, str(Path(__file__).with_name('selection-host.py')),
                    *(['--baseline', args.baseline] if args.baseline else [])], check=True)
