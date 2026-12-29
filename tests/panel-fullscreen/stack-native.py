#!/usr/bin/env python3
r"""Generate a Windows Qt 6 test. Run on a disposable desktop, never the live shell.

python stack-native.py <fresh-dir> [--source-ref <git-ref>]
From that directory, with a matching Qt SDK and MSVC environment:
cl /std:c++20 /EHsc /Zc:__cplusplus /permissive- /MD /I"%QTDIR%\include" stack.cpp /link /LIBPATH:"%QTDIR%\lib" Qt6Gui.lib Qt6Core.lib user32.lib dwmapi.lib
stack.exe --isolated-desktop
"""
import argparse
from pathlib import Path
import subprocess

here = Path(__file__).resolve().parent
repo = here.parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('out', type=Path)
parser.add_argument('--source-ref')
args = parser.parse_args()


def read(name):
    path = 'engine/src/windows/' + name
    if args.source_ref:
        return subprocess.check_output(['git', '-C', repo, 'show', f'{args.source_ref}:{path}'], text=True)
    return (repo / path).read_text(encoding='utf-8')


def span(text, start, end):
    if text.count(start) != 1:
        raise ValueError(start)
    pos = text.index(start)
    return text[pos:text.index(end, pos)]


panel = read('panel_window.cpp')
util = read('util.cpp')
# Keep the actual poll callback, fullscreen policy, placement and overlay batch.
# Drop virtual desktop migration and supply foreground bounds in the fixture.
fixture = (here / 'stack-native.cpp').read_text(encoding='utf-8')
prelude, rest = fixture.split('// Production helpers')
adapter, test = rest.split('// Production stack')
parts = [
    prelude,
    span(read('panel_window.hpp'), 'enum class PanelLayer :', 'enum class PanelKeyboardFocus'),
    span(util, 'HWND hwndOf(', 'RECT toRECT('),
    span(util, 'bool isOwnProcessWindow(', '\nnamespace {'),
    span(panel, 'bool overlaps(HWND', 'bool positionUnchanged('),
    adapter,
    span(panel, 'class WinPanelStack {', '\n\t\t\tQObject::connect(\n'),
    '        }\n        return stack;\n    }',
    span(panel, '\tvoid addPanel(', '\nbool WinProxiedWindow::event('),
    span(panel, 'void WinPanelWindow::updateLayer()', 'bool WinPanelWindow::reservesSpace()'),
    test,
]
args.out.mkdir(parents=True, exist_ok=False)
(args.out / 'stack.cpp').write_text('\n'.join(parts), encoding='utf-8')
