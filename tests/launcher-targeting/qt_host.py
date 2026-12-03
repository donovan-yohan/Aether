#!/usr/bin/env python3
"""Mount production shortcut, state and drawer bindings with recorded Windows inputs."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
os.environ.setdefault("QT_QUICK_BACKEND", "software")
from PySide6.QtCore import QUrl
from PySide6.QtGui import QGuiApplication
from PySide6.QtQml import QQmlComponent, QQmlEngine

repo = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("output", type=Path, help="fresh directory for temporary QML imports")
baseline = parser.add_mutually_exclusive_group()
baseline.add_argument("--source-ref", help="override shortcut/state bytes from this Git ref for a baseline control")
baseline.add_argument("--shell-overlay", type=Path, help="root containing captured daemons/Shortcuts.qml and services/ShellState.qml")
args = parser.parse_args()
args.output.mkdir(parents=True, exist_ok=False)

if not args.source_ref and not args.shell_overlay:
    native = (repo / "engine/src/windows/system/input.cpp").read_text(encoding="utf-8")
    lookup = re.findall(r"^QuickshellScreenInfo\* Input::cursorScreen\(\) \{\n[\s\S]*?^\}", native, re.M)
    assert len(lookup) == 1, "missing or ambiguous production cursor lookup"
    (args.output / "cursor-screen.inc").write_text(lookup[0] + "\n", encoding="utf-8")
    binary = args.output / "cursor-fixture"
    subprocess.run([os.environ.get("CXX", "c++"), "-std=c++20", "-Wall", "-Wextra", "-Werror", "-I", args.output,
                    repo / "tests/launcher-targeting/cursor-fixture.cpp", "-o", binary], check=True)
    subprocess.run([binary.resolve()], check=True)

q = "import QtQuick\n"
s = "pragma Singleton\n" + q


def module(name, definitions):
    directory = args.output.joinpath(*name.split("."))
    directory.mkdir(parents=True, exist_ok=True)
    lines = [f"module {name}"]
    for kind, data in definitions.items():
        lines.append(f"{'singleton ' if data.startswith('pragma Singleton') else ''}{kind} 1.0 {kind}.qml")
        (directory / f"{kind}.qml").write_text(data, encoding="utf-8")
    (directory / "qmldir").write_text("\n".join(lines) + "\n", encoding="utf-8")


def source(path, compare=False):
    if compare and args.source_ref:
        return subprocess.check_output(["git", "-C", repo, "show", f"{args.source_ref}:{path}"], text=True)
    if compare and args.shell_overlay:
        return (args.shell_overlay / path.removeprefix("shell/")).read_text(encoding="utf-8-sig")
    return (repo / path).read_text(encoding="utf-8")


module("Quickshell", {
    "Scope": q + "Item {}", "Singleton": q + "Item {}", "ShellRoot": q + "Item {}",
    "PersistentProperties": q + "QtObject {}",
    "ShellScreen": q + "QtObject { property string name; property var monitor }",
    "Variants": q + '''import QtQml.Models
        Instantiator { readonly property var instances: {
            const out = []; for (let i = 0; i < count; i++) out.push(objectAt(i)); return out;
        }}''',
})
module("Quickshell.Io", {"IpcHandler": q + '''import Quickshell.Windows
    QtObject {
        property string target
        Component.onCompleted: if (target === "drawers") Hotkeys.drawers = this;
    }'''})
module("Quickshell.Hyprland", {
    "GlobalShortcut": source("engine/src/windows/hyprland/qml/GlobalShortcut.qml"),
})
module("Quickshell.Windows", {
    "Input": s + '''QtObject {
        property var cursor
        property string legacyName
        property int samples
        function cursorScreen() { ++samples; return cursor; }
        function cursorPosition() { ++samples; return { screen: legacyName }; }
    }''',
    "Hotkeys": s + '''QtObject {
        property var drawers
        property var shortcuts: ({})
        function registerShortcut(shortcut) { shortcuts[shortcut.appid + ':' + shortcut.name] = shortcut; }
        function unregisterShortcut(shortcut) { delete shortcuts[shortcut.appid + ':' + shortcut.name]; }
        function globalShortcut(binding) {
            const shortcut = shortcuts[binding.name];
            if (binding.action !== 'global' || !shortcut)
                throw new Error('not a registered global binding: ' + JSON.stringify(binding));
            return shortcut;
        }
        function tap(binding) {
            // Windows HotkeyManager delivers press and release for Phase::Tap to GlobalShortcut.
            const shortcut = globalShortcut(binding);
            shortcut.pressed();
            shortcut.released();
        }
    }''',
})
module("Caelestia", {"CUtils": s + "QtObject {}"})
module("Caelestia.Config", {"Config": s + "QtObject { property QtObject sidebar: QtObject { property bool enabled: true } }"})
module("qs.components", {"ScreenState": source("shell/components/ScreenState.qml")})
module("qs.components.misc", {"CustomShortcut": source("shell/components/misc/CustomShortcut.qml")})
module("qs.modules.aetherbar", {"AetherBarConfig": s + "QtObject {}"})
module("qs.modules.nexus", {"WindowFactory": s + "QtObject {}"})
module("qs.modules.aethersettings", {"AetherSettings": s + "QtObject {}"})
module("qs.modules.rice", {"RiceFactory": s + "QtObject {}"})
module("qs.services", {
    "ShellState": source("shell/services/ShellState.qml", compare=True),
    "Screens": s + "import Quickshell\nQtObject { property list<ShellScreen> screens }",
    "Hypr": s + '''QtObject {
        property var focusedMonitor
        property var focusedWorkspace
        function monitorFor(screen) { return screen.monitor; }
        function hasFullscreenOn(workspace, monitor) { return !!monitor?.fullscreen; }
        function hasFullscreenOnSelectedWorkspace(monitor) { return !!monitor?.fullscreen; }
    }''',
    "WinSettings": s + '''QtObject {
        property bool distroMode
        property string command
        function distroCommand(action) { command = action; }
    }''',
})

shutil.copyfile(repo / "tests/launcher-targeting/Fixture.qml", args.output / "Fixture.qml")
(args.output / "Shortcuts.qml").write_text(source("shell/daemons/Shortcuts.qml", compare=True), encoding="utf-8")

# Mount the exact physical-screen-to-drawer-state binding as real Qt window visibility.
state_line = "readonly property ScreenState screenState: ShellState.forScreen(screen)"
drawer = source("shell/modules/drawers/ContentWindow.qml")
assert drawer.count(state_line) == 1
(args.output / "Drawer.qml").write_text(q + '''import Quickshell
import qs.components
import qs.services
Window {
    required property ShellScreen targetScreen
    width: 80; height: 50
    ''' + state_line.replace("forScreen(screen)", "forScreen(targetScreen)") + '''
    visible: screenState?.launcher ?? false
}''', encoding="utf-8")

keybinds = json.loads(source("shell/defaults/windows/keybinds.json"))["binds"]
launcher = [x for x in keybinds if x.get("keys") == "Super" and x.get("name") == "caelestia:launcher"]
assert len(launcher) == 1 and launcher[0]["onRelease"] is True
dashboard = [x for x in keybinds if x.get("keys") == "Super+A" and x.get("name") == "caelestia:dashboard"]
assert len(dashboard) == 1 and not dashboard[0].get("onRelease", False)
app = QGuiApplication([])
engine = QQmlEngine()
engine.addImportPath(str(args.output.resolve()))
component = QQmlComponent(engine, QUrl.fromLocalFile(str(args.output.resolve() / "Fixture.qml")))
assert component.isReady(), '\n'.join(str(error) for error in component.errors())
fixture = component.create()
assert fixture is not None, '\n'.join(str(error) for error in component.errors())
fixture.setProperty("bindingsJson", json.dumps({"launcher": launcher[0], "dashboard": dashboard[0]}))
app.processEvents()
result = fixture.runCases()
print(result, flush=True)
if result != "PASS launcher targeting":
    raise SystemExit(1)
