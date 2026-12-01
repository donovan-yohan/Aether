#!/usr/bin/env python3
"""Exercise shipping canvas admission/publication, with WM/native endpoints held."""
import os
from pathlib import Path
import subprocess
import tempfile

root = Path(os.environ.get('AETHER_PROBE_SOURCE', Path(__file__).resolve().parents[2]))
src = root / 'aetherwm/komorebi/src'
text = (src / 'hypr/special.rs').read_text()
start = text.index('pub fn canvas_toggle(')
stop = text.index('/// tells the shells (IPC)', start)
observer = text[text.index('pub fn canvas_workspace_shown('):text.index('static CANVAS: LazyLock')]
observer = observer.replace('std::thread::spawn', 'hold_leave_worker')
cap = next(line for line in (src / 'hypr/ipc.rs').read_text().splitlines()
           if line.startswith('pub const IDS_PER_MONITOR:'))
fixture = Path(__file__).with_name('canvas-fixture.rs').read_text()
fixture = fixture.replace('CANVAS_TOGGLE_BODY', text[start:stop]).replace('IPC_CAPACITY', cap)
fixture = fixture.replace('CANVAS_OBSERVER_BODY', observer)
with tempfile.TemporaryDirectory(prefix='aether-canvas-') as tmp:
    source = Path(tmp) / 'canvas.rs'
    binary = Path(tmp) / 'canvas'
    source.write_text(fixture)
    subprocess.run(['rustc', '--edition=2024', '--test', str(source), '-o', str(binary)], check=True)
    subprocess.run([str(binary), '--test-threads=1'], check=True)
