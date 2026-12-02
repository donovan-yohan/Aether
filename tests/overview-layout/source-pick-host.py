#!/usr/bin/env python3
"""Replay the shipping overview projection and press against recorded DWM destinations."""
from pathlib import Path
import json
import re
import subprocess
import tempfile

here = Path(__file__).resolve().parent
src = here.parents[1] / 'aetherwm/komorebi/src'
ov = (src / 'overview.rs').read_text(encoding='utf-8')

def item(text, start):
    indent = start[:len(start)-len(start.lstrip())]
    return re.search(r'^' + re.escape(start) + r'.*?^' + indent + r'}$', text, re.M | re.S)[0]

parts = [item(ov, 'struct Screen {'), '#[derive(Default)]\n' + item(ov, 'struct Thumb {'),
         item(ov, 'struct Press {'), 'impl Press {' + item(ov, '    fn new(screen: usize,') + '}',
         item(ov, 'fn screen_under('),
         item((src / 'overview_motion.rs').read_text(), 'pub(crate) fn bounded_pose('),
         'impl Screen {']
for name in ['centre', 'camera', 'uncamera', 'place', 'tile_at_canvas', 'painted_tile_at', 'hit', 'drop_target']:
    start = f'    fn {name}('
    if start in ov:
        parts.append(item(ov, start))
parts.append('}')
source = (here / 'source-pick-fixture.rs').read_text(encoding='utf-8')
source = source.replace('"GESTURE_PATH"', json.dumps(str(src / 'overview_gesture.rs'), ensure_ascii=False))
with tempfile.TemporaryDirectory(prefix='overview-pick-') as tmp:
    program = Path(tmp) / 'pick.rs'
    binary = Path(tmp) / 'pick'
    program.write_text(source + '\n' + '\n'.join(parts), encoding='utf-8')
    subprocess.run(['rustc', '--edition=2024', '--test', str(program), '-o', str(binary)], check=True)
    subprocess.run([str(binary), '--test-threads=1'], check=True)
