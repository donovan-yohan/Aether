"""Run with PySide6. Exercise Caelestia QML bindings offscreen, not native Windows input."""
import os
from pathlib import Path
import re
import subprocess
import unittest

os.environ.setdefault('QT_QPA_PLATFORM', 'offscreen')
from PySide6.QtCore import QEventLoop, QTimer, QUrl
from PySide6.QtGui import QGuiApplication
from PySide6.QtQml import QQmlComponent, QQmlEngine, QQmlExpression
from PySide6.QtQuick import QQuickWindow
from PySide6.QtTest import QTest

repo = Path(__file__).resolve().parents[2]
app = QGuiApplication([])


def source(path):
    ref = os.environ.get('SHELL_SOURCE_REF')
    if ref:
        return subprocess.check_output(['git', '-C', repo, 'show', f'{ref}:shell/{path}'], text=True)
    return (repo / 'shell' / path).read_text(encoding='utf-8')


def one(text, pattern):
    match, = re.findall(pattern, text, re.M | re.S)
    return match


class Shell(unittest.TestCase):
    def mount(self, body):
        self.engine = QQmlEngine()
        self.component = QQmlComponent(self.engine)
        code = 'import QtQuick\nItem { id: root\n' + body + '\n}'
        self.component.setData(code.encode(), QUrl())
        self.assertTrue(self.component.isReady(), self.component.errorString())
        self.root = self.component.create()
        self.assertIsNotNone(self.root, self.component.errorString())

    def js(self, code):
        expr = QQmlExpression(self.engine.contextForObject(self.root), self.root, code)
        result, _ = expr.evaluate()
        self.assertFalse(expr.hasError(), expr.error().toString())
        return result

    def switcher(self):
        qml = source('modules/switcher/Switcher.qml')
        state = one(qml, r'^    property bool open:.*?(?=^    readonly property var windows:)')
        methods = one(qml, r'^    function show\(.*?(?=^    CustomShortcut)')
        screen = one(qml, r'^            screen: ([^\n]+)')
        bindings = (state + methods + 'property var target: ' + screen)
        self.mount('''
            property var screens: [{name: 'left'}, {name: 'right'}]
            property var focusedMonitor: screens[0]
            property var cursor: screens[1]
            property int samples: 0
            function cursorScreen() { samples++; return cursor }
            function monitorFor(s) { return s }
            property int activations: 0
            property var windows: [ {}, {minimized: true, activate: () => ++activations}, {} ]
        ''' + bindings.replace('Quickshell.', 'root.').replace('Hypr.', 'root.').replace('QW.Input.', 'root.'))

    def test_task_view_pins_the_pointer_display_until_close(self):
        self.switcher()
        self.root.show(True, 0)
        self.assertEqual(self.js('target.name'), 'right')
        self.js('cursor = screens[0]; focusedMonitor = screens[1]; focusedMonitor = screens[0]')
        self.assertEqual(self.js('target.name'), 'right')
        self.root.cancel()
        self.js('cursor = null; focusedMonitor = screens[1]')
        self.root.show(False, 1)
        self.assertEqual(self.js('target.name'), 'right')
        self.root.show(False, 1)
        self.assertEqual(self.js('samples'), 2)
        self.root.cancel()
        self.js('cursor = screens[0]')
        self.root.show(False, 1)
        self.assertEqual(self.js('target.name'), 'left')
        self.js('cursor = screens[1]')
        self.assertEqual(self.js('target.name'), 'left')

    def test_reverse_switch_and_wrap(self):
        self.switcher()
        self.root.show(False, -1)
        self.assertEqual(self.js('index'), 2)
        self.root.move(1)
        self.assertEqual(self.js('index'), 0)
        self.root.move(-1)
        self.assertEqual(self.js('index'), 2)

    def test_late_alt_release(self):
        self.switcher()
        self.root.show(False, 1)
        self.root.cancel()
        self.root.commit()
        self.assertTrue(self.js('windows[1].minimized'))
        self.assertEqual(self.js('activations'), 0)
        self.root.show(False, 1)
        self.root.commit()
        self.root.commit()
        self.assertFalse(self.js('windows[1].minimized'))
        self.assertEqual(self.js('activations'), 1)

    def test_workspace_labels_use_local_slot_not_page_or_modulo(self):
        path = 'modules/bar/components/workspaces/'
        bar = source(path + 'Workspaces.qml')
        tile = source(path + 'Workspace.qml')
        trim = one(source('services/Hypr.qml'), r'^    function trimWsName\(.*?^    }')
        delegate = one(bar, r'^            delegate: Workspace \{(.*?)^            }')
        route = '\n'.join(re.findall(r'^                panelRoute: [^\n]+', delegate, re.M))
        props = one(tile, r'^    required property int ws\n(.*?)^    required property HyprlandMonitor')
        text = one(tile, r'^            text: (\{\n                if \(root.focused\).*?^            })')
        self.mount(trim + '''
            property var panelRoute: ({base: 10, slot: 1, capacity: 12})
            property var workspaces: ({values: []})
            property var config: ({bar:{workspaces:{capitalisation: 0}}})
            property var casing: ({Upper: 1, Lower: 2})
            component Tile: Item {
                id: tile
                property int ws: 11
                property int monitor: 2
                property bool focused: false
                property bool isOccupied: false
                property string label
                property string activeLabel
                property string occupiedLabel
        ''' + props + '\nproperty string result: ' + text.replace('root.', 'tile.').replace('Hypr.', 'root.')
            .replace('Config.', 'root.config.').replace('BarWorkspaceCapitalisation.', 'root.casing.') +
            '\n}\nTile { id: cell\n' + route + '\n}')
        self.assertEqual(self.js('cell.result'), '1')
        self.js('cell.ws = 21')
        self.assertEqual(self.js('cell.result'), '11')
        self.js('workspaces = {values:[{id:21, name:"Peer", monitor:3}, {id:21, name:"Studio", monitor:2}]}')
        self.assertEqual(self.js('cell.result'), 'S')
        self.js('cell.label = "custom"')
        self.assertEqual(self.js('cell.result'), 'custom')
        self.js('cell.label = ""; panelRoute = null; cell.ws = 18')
        self.assertEqual(self.js('cell.result'), '18')

    def test_layout_lookup_still_starts_without_windows_xkb(self):
        qml = source('modules/bar/popouts/kblayout/KbLayoutModel.qml')
        start = one(qml, r'^    function start\(\).*?^    }')
        pretty = one(qml, r'^    function _pretty\(token\).*?^    }')
        self.mount('''
            property string os: "windows"
            property var xkbXmlBase: ({ running: false })
            property var getKbLayoutOpt: ({ running: false })
            property var _xkbMap: ({})
            function trCtx(text, context) { return text }
        ''' + (start + '\n' + pretty).replace('Qt.platform.os', 'root.os').replace('Tr.', 'root.'))
        self.root.start()
        self.assertTrue(self.js('getKbLayoutOpt.running'))
        self.assertFalse(self.js('xkbXmlBase.running'))
        self.assertEqual(self.js('_pretty("us")'), 'US')
        self.assertEqual(self.js('_pretty("us(dvorak)")'), 'US (dvorak)')
        self.js('os = "linux"; getKbLayoutOpt.running = false')
        self.root.start()
        self.assertTrue(self.js('xkbXmlBase.running && getKbLayoutOpt.running'))
        self.assertEqual(self.js('_xkbMap = {us:"English"}; _pretty("us")'), 'US - English')

    def test_notification_history_drops_only_live_actions(self):
        qml = source('services/Notifs.qml')
        save = one(qml, r'^        onTriggered: (storage.setText\(.*?\n +}\)\)\)\))')
        load = one(qml, r'^        onLoaded: (\{.*?^        })')
        self.mount('''
            property bool loaded: false
            property var list: []
            property string saved
            property var storage: root
            function setText(value) { saved = value }
            function text() { return saved }
            property var notifComp: ({createObject: (owner, row) => row})
            property int invoked: 0
            property var notClosed: [{notificationId: "new", summary: "Mail", body: "Message", actions: [
                {text: "Read", invoke: () => ++invoked}]}]
        ''' + 'function save() { ' + save + ' }\nfunction load() ' + load)
        self.root.save()
        self.js('notClosed[0].actions[0].invoke()')
        self.assertEqual(self.js('invoked'), 1)
        self.assertTrue(self.js('JSON.parse(saved)[0].actions === undefined'))
        self.assertEqual(self.js('JSON.parse(saved)[0].notificationId'), 'new')
        self.js('saved = JSON.stringify([{id: "old", summary: "Mail", actions:[{text:"Read"}]}])')
        self.root.load()
        self.assertTrue(self.js('loaded && list[0].notificationId === "old" && list[0].summary === "Mail"'))
        self.assertFalse(self.js('!!list[0].actions?.length'))

    def test_active_icon_recovers_after_unknown_and_broken_apps(self):
        qml = source('modules/bar/popouts/ActiveWindow.qml')
        icon = one(qml, r'^                implicitSize: details.implicitHeight\n(.*?)^            }')
        self.mount('''
            property var activeToplevel: ({lastIpcObject: {class: 'unknown'}})
            function heuristicLookup(cls) { return cls === 'editor' ? {icon:'edit'} : null }
            function shellPath(path) { return path }
            function getAppIcon(cls, fallback) { return heuristicLookup(cls)?.icon || fallback }
            property string os: 'windows'
            function iconPath(name, check) { return ['unknown', 'image-missing'].includes(name) && check ? '' : name }
            Item { id: icon; property string source; property int status: Image.Ready
        ''' + re.sub(r'\b(Hypr|Quickshell|DesktopEntries|Icons)\.', 'root.', icon)
            .replace('Qt.platform.os', 'root.os') + '}')
        self.assertEqual(self.js('icon.source'), 'assets/app-generic.svg')
        self.js('activeToplevel = {lastIpcObject:{class:"broken"}}')
        self.assertEqual(self.js('icon.source'), 'broken')
        self.js('icon.status = Image.Error')
        self.assertEqual(self.js('icon.source'), 'assets/app-generic.svg')
        self.js('icon.status = Image.Ready; activeToplevel = {lastIpcObject:{class:"editor"}}')
        self.assertEqual(self.js('icon.source'), 'edit')
        self.js('os = "linux"; activeToplevel = {lastIpcObject:{class:"unknown"}}')
        self.assertEqual(self.js('icon.source'), 'assets/app-generic.svg')
        self.js('activeToplevel = {lastIpcObject:{class:"editor"}}')
        self.assertEqual(self.js('icon.source'), 'edit')

    def test_reused_search_reclaims_focus_from_session(self):
        def handlers(panel):
            return one(source(f'modules/{panel}/Content.qml'),
                       r'Component.onCompleted: forceActiveFocus\(\)\s+Connections \{.*?^        }')

        self.mount('''
            property QtObject screenState: QtObject {
                property bool launcher: true
                property bool session: true
            }
            function cancelOpen() {}
            QtObject { id: resultMenu; function close() {} }
            Item { id: logout
        ''' + handlers('session') + '''
            }
            TextInput { id: search
        ''' + handlers('launcher') + '\n}')
        window = QQuickWindow()
        self.addCleanup(window.close)
        self.root.setParentItem(window.contentItem())
        window.show()
        window.requestActivate()
        self.assertTrue(QTest.qWaitForWindowActive(window))
        self.js('screenState.launcher = false')
        self.assertTrue(self.js('logout.activeFocus'))
        self.js('screenState.launcher = true')
        self.assertTrue(self.js('search.activeFocus'))
        QTest.keyClick(window, 'x')
        self.assertEqual(self.js('search.text'), 'x')
        self.js('screenState.launcher = false; screenState.session = false')
        self.assertFalse(self.js('search.activeFocus'))
        self.assertEqual(self.js('search.text'), '')

    def test_launcher_does_not_unload_during_same_frame_close(self):
        qml = source('modules/launcher/Wrapper.qml')
        transition = one(qml, r'^    property real fullH:.*?(?=^    visible:)')
        active = one(qml, r'^        id: content\n.*?^        (active: [^\n]+)')
        self.mount('''
            property bool shouldBeActive: false
            visible: false
            property int created: 0
        ''' + transition + 'Loader { id: content\n' + active + '''
            sourceComponent: Item { Component.onCompleted: root.created++ }
        }''')
        self.js('shouldBeActive = true; shouldBeActive = false')
        self.assertTrue(self.js('!!content.item && !visible'))
        self.js('shouldBeActive = true')
        self.assertEqual(self.js('created'), 1)
        self.js('shouldBeActive = false')
        loop = QEventLoop()
        QTimer.singleShot(1200, loop.quit)
        loop.exec()
        self.assertTrue(self.js('!content.item'))

    def test_launcher_input_tracks_the_animated_panel(self):
        qml = source('modules/drawers/Regions.qml')
        region = one(qml, r'^        panel: root.panels.launcher\n(.*?)^    }')
        self.mount('''
            property int borderThickness: 5
            property var win: ({ height: 1000 })
            property var panels: ({ launcher: launcher })
            Item { id: launcher; property bool centred: true; property real offsetScale: 0.5
                   y: 380; height: 200 }
            Item { id: mask; property Item panel: launcher
        ''' + region + '}')
        self.assertEqual(self.js('[mask.y, mask.height].join()'), '385,200')
        self.js('launcher.y = 260; launcher.height = 400; launcher.offsetScale = 0')
        self.assertEqual(self.js('[mask.y, mask.height].join()'), '265,400')
        self.js('launcher.centred = false; launcher.offsetScale = 0.5')
        self.assertEqual(self.js('[mask.y, mask.height].join()'), '795,205')


if __name__ == '__main__':
    unittest.main()
