#!/usr/bin/env python3
"""Run the native overview frame loop with a deterministic clock and no Win32 effects."""
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / 'aetherwm/komorebi/src'


def function(source, name):
    # These ordinary top-level functions end at the next unindented brace.
    match = re.search(rf'(?m)^fn {name}\b.*?^}}', source, re.S)
    assert match is not None, name
    return match.group()


native = (SRC / 'overview.rs').read_text(encoding='utf-8')
looks = (SRC / 'hypr/looks.rs').read_text(encoding='utf-8')
legacy = ''
if 'fn ease_out_cubic(' in native:
    zoom = re.search(r'(?m)^const ZOOM: .*?;$', native)
    assert zoom is not None
    legacy = zoom.group() + '\n' + function(native, 'ease_out_cubic')

with tempfile.TemporaryDirectory(prefix='aether-overview-motion-') as scratch:
    stage = Path(scratch)
    for name in ['animation/curve.rs', 'overview_motion.rs', 'hypr/conf.rs']:
        shutil.copyfile(SRC / name, stage / Path(name).name)
    (stage / 'hypr').mkdir()
    (stage / 'conf.rs').rename(stage / 'hypr/conf.rs')
    program = (Path(__file__).with_name('loop-fixture.rs')).read_text(encoding='utf-8')
    # The shared parser also recognizes per-display layouts; only its prefix is needed here.
    layout = SRC / 'hypr/display_layout.rs'
    if layout.exists():
        prefix = re.search(r'(?m)^pub\(super\) const PREFIX: .*?;$', layout.read_text())
        assert prefix
        program = program.replace('mod hypr {', 'mod hypr {\n    mod display_layout { ' + prefix[0] + ' }', 1)
    functions = '\n'.join(function(looks, name) for name in ('builtin_bezier', 'bezier', 'leaf', 'duration', 'resolve_overview_motion')
                          if re.search(rf'(?m)^fn {name}\b', looks))
    functions = functions.replace('super::conf::Animation', 'conf::Animation')
    has_resolver = 'fn resolve_overview_motion(' in functions
    (stage / 'host.rs').write_text(program + '\n' + legacy + '\n' + function(native, 'animate') + '\n' + functions, encoding='utf-8')
    args = ['--cfg', 'has_resolver'] if has_resolver else []
    binary = stage / 'host'
    subprocess.run(['rustc', '--edition=2024', '--test', *args, str(stage / 'host.rs'), '-o', str(binary)], check=True)
    subprocess.run([str(binary), 'overview_loop::'], check=True)
