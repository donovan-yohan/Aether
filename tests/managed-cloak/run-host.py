#!/usr/bin/env python3
"""Run the production Qt tracker and WM state parser with a Win32 facade (macOS, Qt 6)."""
import argparse
import os
from pathlib import Path
import subprocess as sp
import tempfile

here = Path(__file__).resolve().parent
root = here.parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--source-ref', help='read production sources from a Git ref')
args = parser.parse_args()


def source(name):
    path = 'engine/src/windows/' + name
    if args.source_ref:
        return sp.check_output(['git', '-C', root, 'show', f'{args.source_ref}:{path}'], text=True)
    return (root / path).read_text()


def span(text, start, end):
    i = text.index(start)
    return text[i:text.index(end, i)]


def qt(key):
    return Path(sp.check_output([os.getenv('QMAKE', 'qmake6'), '-query', key], text=True).strip())


vd = source('virtual_desktops.cpp')
wt = source('window_tracker.cpp')
parts = [
    span(vd, 'QJsonArray elementsOf(', '\n'),
    span(vd, 'qsizetype VirtualDesktops::windowDesktopIndex(', 'void VirtualDesktops::sendShortcut('),
    span(vd, 'bool VirtualDesktops::hidesWindow(', 'void VirtualDesktops::showOwn('),
    # Install the production socket callbacks on a private local server, without spawning a WM.
    'void VirtualDesktops::komorebiSubscribe() {\n' + span(vd, 'QObject::connect(this->komorebiServer,',
        'this->komorebiRetry.setInterval(') + '}',
    span(vd, 'void VirtualDesktops::komorebiSubscribe(', 'QString VirtualDesktops::specialName(').split('\n}\n', 1)[1],
    span(wt, 'constexpr int MOVING_FLUSH_MS', 'bool onlyForTracked('),
    span(wt, 'constexpr const wchar_t* UWP_FRAME_CLASS', 'QString appUserModelIdOf(HWND'),
    span(wt, 'QString processImagePath(', 'bool covers('),
    span(wt, 'bool isShown(', '} // namespace'),
    span(wt, 'TrackedWindow::TrackedWindow(', 'TrackedWindow* TrackedWindow::owner('),
    span(wt, 'void TrackedWindow::refreshIdentity(', 'void TrackedWindow::refreshState('),
    span(wt, 'void TrackedWindow::refreshDesktop(', 'void TrackedWindow::activate('),
    span(wt, 'WindowTracker::WindowTracker()', 'void WindowTracker::startEventThread('),
    span(wt, 'void WindowTracker::onEvent(', 'void WindowTracker::noteMoveSize('),
    span(wt, 'void WindowTracker::schedule()', 'void WindowTracker::rescan('),
    span(wt, 'void WindowTracker::onDesktopsChanged()', '} // namespace'),
]
lib = qt('QT_INSTALL_LIBS')
moc = qt('QT_INSTALL_LIBEXECS') / 'moc'
with tempfile.TemporaryDirectory(prefix='managed-cloak-') as temp:
    out = Path(temp)
    (out / 'production.inc').write_text('\n'.join(parts))
    (out / 'qt_windows.h').touch()  # Win32 declarations supplied by the fixture
    flags = [f'-F{lib}', f'-I{out}']
    links = [f'-Wl,-rpath,{lib}']
    for module in ['QtCore', 'QtGui', 'QtNetwork']:
        flags.append(f'-I{lib}/{module}.framework/Headers')
        links += ['-framework', module]
    for name in ['window_tracker', 'virtual_desktops']:
        header = out / (name + '.hpp')
        header.write_text(source(header.name))
        sp.run([moc, *flags, header, '-o', out / (name + '.moc')], check=True)
    binary = out / 'check'
    sp.run([os.getenv('CXX', 'c++'), '-std=c++20', '-Wall', '-Wextra', '-Werror', *flags, here / 'fixture.cpp',
            *links, '-o', binary], check=True)
    raise SystemExit(sp.run([binary], timeout=10).returncode)
