#!/usr/bin/env python3
"""Exercise engine sources with QtCore, QtGui and recording Win32 boundaries (macOS, Qt 6)."""
import argparse
import os
from pathlib import Path
import re
import subprocess as sp
import tempfile

here = Path(__file__).resolve().parent
root = here.parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--source-ref', help='read engine files from a Git ref')
args = parser.parse_args()


def source(path):
    path = 'engine/src/' + path
    if args.source_ref:
        return sp.check_output(['git', '-C', root, 'show', f'{args.source_ref}:{path}'], text=True)
    return (root / path).read_text()


def qt(key):
    return Path(sp.check_output([os.getenv('QMAKE', 'qmake6'), '-query', key], text=True).strip())


def function(text, signature):
    matches = re.findall('^' + re.escape(signature) + r'\([\s\S]*?^\}', text, re.M)
    if len(matches) != 1:
        raise ValueError(signature)
    return matches[0]


lib = qt('QT_INSTALL_LIBS')
moc = qt('QT_INSTALL_LIBEXECS') / 'moc'
flags = [f'-F{lib}', f'-I{lib}/QtCore.framework/Headers']
with tempfile.TemporaryDirectory(prefix='engine-community-') as temp:
    out = Path(temp)
    backend = source('windows/desktopentry_backend.cpp')
    paths = function(backend, 'QStringList WindowsDesktopEntryBackend::watchPaths')
    if 'WindowsDesktopEntryBackend::shallowWatchPaths(' in backend:
        paths += '\n' + function(backend, 'QStringList WindowsDesktopEntryBackend::shallowWatchPaths')
    (out / 'paths.inc').write_text(paths)
    entries = source('core/desktopentry.hpp')
    scan = function(backend, 'QList<ParsedDesktopEntryData> WindowsDesktopEntryBackend::scan')
    extra = scan[scan.index('\n\t}', scan.index('while (enumItems->Next')) + 3:scan.index('\n\t{\n\t\tQMutexLocker locker')]
    (out / 'entries.inc').write_text(entries[entries.index('struct DesktopActionData'):entries.index('class DesktopEntryBackend')]
        + backend[backend.index('QString normalizedExe('):backend.index('QString linkTarget(')])
    (out / 'extra.inc').write_text(extra)
    (out / 'lookup.inc').write_text(function(backend, 'QString WindowsDesktopEntryBackend::aliasFor')
        + '\n' + function(source('core/desktopentry.cpp'), 'DesktopEntry* DesktopEntryManager::byId'))
    route = function(backend, 'void launchToken')
    (out / 'shortcut-route.inc').write_text(route[route.index('COINIT_APARTMENTTHREADED);') + len('COINIT_APARTMENTTHREADED);'):
                                                   route.index('ComPtr<IApplicationActivationManager>')])
    (out / 'icon.inc').write_text(function(source('windows/appicon.cpp'), 'QString parsingNameForKey'))
    (out / 'warnings.inc').write_text(function(source('core/generation.cpp'), 'void EngineGeneration::onEngineWarnings'))
    (out / 'desktopentrymonitor.hpp').write_text(source('core/desktopentrymonitor.hpp'))
    (out / 'desktopentrymonitor.cpp').write_text(source('core/desktopentrymonitor.cpp'))
    (out / 'desktopentry.hpp').touch()
    (out / 'backgroundpool.hpp').touch()
    sp.run([moc, *flags, out / 'desktopentrymonitor.hpp', '-o', out / 'monitor.moc'], check=True)
    for name in ['plugin.cpp', 'plugin.hpp']:
        (out / name).write_text(source('core/' + name))
    (out / 'generation.hpp').touch()
    (out / 'logcat.hpp').write_text('#define QS_LOGGING_CATEGORY Q_LOGGING_CATEGORY\n')
    mask = source('windows/input_mask.cpp')
    constants = mask[mask.index('constexpr UINT WM_QS_CURSOR_MOVED'):mask.index('constexpr auto MESSAGE_WINDOW_CLASS')]
    hook = function(mask, 'LRESULT CALLBACK InputMaskTracker::mouseHookProc')
    window = function(mask, 'InputMaskTracker::messageWindowProc')
    (out / 'drag.inc').write_text(constants + hook + '\nLRESULT CALLBACK\n' + window)
    panel = source('windows/panel_window.cpp')
    start = panel.index('bool WinPanelWindow::isVisibleDirect()')
    end = panel.index('void WinPanelWindow::followFocusedScreen()', start)
    (out / 'visibility.inc').write_text(panel[start:end])
    handler = function(panel, 'bool WinPanelWindow::handleNativeMessage')
    (out / 'appbar.inc').write_text(handler[handler.index('if (msg->message == WinAppBar::callbackMessage()'):
                                            handler.index('if (msg->message == WinAppBar::taskbarCreatedMessage()')])
    sp.run([moc, '-i', *flags, here / 'fixture.cpp', '-o', out / 'fixture.moc'], check=True)
    binary = out / 'check'
    sp.run([os.getenv('CXX', 'c++'), '-std=c++20', '-Wall', '-Wextra', '-Werror', *flags,
            '-I', out, here / 'fixture.cpp', '-framework', 'QtCore', '-framework', 'QtGui', f'-Wl,-rpath,{lib}',
            '-o', binary], check=True)
    raise SystemExit(sp.run([binary, '-platform', 'offscreen'], timeout=15).returncode)