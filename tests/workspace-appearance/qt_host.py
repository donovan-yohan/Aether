import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import time

os.environ.setdefault('QT_QPA_PLATFORM', 'offscreen')
os.environ.setdefault('QT_QUICK_BACKEND', 'software')
os.environ.setdefault('QT_QUICK_CONTROLS_STYLE', 'Basic')
from PySide6.QtCore import QUrl, Qt, qVersion, qInstallMessageHandler
from PySide6.QtGui import QGuiApplication, QColor, QImage
from PySide6.QtQuick import QQuickView
from PySide6.QtTest import QTest

repo = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser()
parser.add_argument('output', type=Path)
parser.add_argument('--broadcast-control', action='store_true')
parser.add_argument('--capture-motion', action='store_true')
args = parser.parse_args()
out = args.output.resolve()
out.mkdir(parents=True)
imports = out / 'imports'


def module(name, definitions):
    directory = imports / name.replace('.', '/')
    directory.mkdir(parents=True, exist_ok=True)
    entries = [f'module {name}']
    for typename, qml in definitions.items():
        singleton = qml.startswith('pragma Singleton') or typename in ('WorkspaceProfiles', 'ShellState')
        entries.append(f'{"singleton " if singleton else ""}{typename} 1.0 {typename}.qml')
        if qml:
            (directory / f'{typename}.qml').write_text(qml)
    (directory / 'qmldir').write_text('\n'.join(entries) + '\n')


q = 'import QtQuick\n'
s = 'pragma Singleton\n' + q
module('Quickshell', {
    'ShellScreen': q + '''QtObject {
        id: screen
        property string name; property string gdi; property int activeId
        property int wmActiveWorkspaceId; property real devicePixelRatio: 1
        readonly property QtObject monitor: QtObject {
            readonly property var activeWorkspace: screen.activeId ? {id: screen.activeId} : null
            readonly property int wmActiveWorkspaceId: screen.wmActiveWorkspaceId
        }
    }''',
    'Quickshell': s + 'QtObject { property list<QtObject> screens }',
    'ShellRoot': q + 'Item {}', 'Singleton': q + 'Item {}', 'PersistentProperties': q + 'Item {}',
    'Variants': q + '''import QtQml.Models
        Instantiator { readonly property var instances: {
            const result = []; for (let i = 0; i < count; i++) result.push(objectAt(i)); return result;
        } }''',
})
module('Quickshell.Hyprland', {'Hyprland': s + 'QtObject { property var appearanceMonitors: []; function appearanceSource(screen) { return screen?.gdi ?? ""; } }'})
module('Quickshell.Windows', {
    'Displays': s + 'QtObject { property var appearanceTargets: [] }',
    'InputSettings': s + 'QtObject { property bool clientAreaAnimations: true }',
    'Input': s + 'QtObject {}',
})
module('Quickshell.Io', {'FileView': q + '''Item {
    property string path; property bool watchChanges; property bool printErrors
    signal loaded(); signal loadFailed(); signal fileChanged()
    function reload() { loaded(); }
    function text() { return fixtureJson; }
    Component.onCompleted: Qt.callLater(reload)
}'''})
module('Caelestia', {'CUtils': s + 'QtObject {}'})
module('Caelestia.Config', {'Tokens': s + '''QtObject {
    readonly property var anim: ({durations: {scale: 1, expressiveFastEffects: 120}, expressiveFastSpatial: 0})
    readonly property var padding: ({large: 12})
    readonly property var spacing: ({medium: 7})
    readonly property var rounding: ({full: 22, large: 4})
    readonly property var font: ({body: {small: Qt.font({family: 'Arial', pixelSize: 14})}, icon: {builders: {medium: {scale: a => ({build: () => ({})})}}}})
}'''})
module('qs.utils', {'Paths': s + "QtObject { readonly property string config: '.' }"})
module('qs.components', {
    'ScreenState': '', 'StyledRect': q + 'Rectangle {}', 'StyledText': q + 'Text {}',
    'StateLayer': q + '''Item { property int cursorShape; property bool disabled; property bool manualPressOverride
        property bool hoverEnabled; property real mouseX; property real mouseY; signal clicked(); function press(x,y) {} }''',
    'MaterialIcon': q + "Item { id: icon; property var fontStyle; property string text; property color color; width: 16; height: 16; Text { anchors.centerIn: parent; font.pixelSize: 16; font.family: 'Arial'; text: icon.text === 'search' ? '⌕' : icon.text; color: icon.color } }",
    'Anim': q + '''NumberAnimation {
        enum Kind { DefaultEffects, StandardSmall }
        property int type
    }''',
    'CAnim': q + 'ColorAnimation {}',
})
module('qs.components.controls', {'TextFieldBase': '', 'SearchBar': '', 'IconButton': q + '''import qs.components
Item {
    enum Kind { Text }
    property int type; property string icon; property real radius
    property bool radiusMorph; property alias stateLayer: st; signal clicked()
    StateLayer { id: st }
}'''})
module('qs.services', {
    'WorkspaceProfiles': '', 'ShellState': '',
    'Screens': s + 'import Quickshell\nQtObject { readonly property var screens: Quickshell.screens }',
    'Hypr': s + '''QtObject {
        property var workspaces: ({values: []}); property int activeWsId: 14
        function monitorFor(screen) { return screen?.monitor ?? null; }
        function panelWorkspace(screen) { return null; }
        function panelWorkspaceGroup(panel, count) { return null; }
    }''',
    'AetherStyle': s + '''QtObject { property color primary: '#bbccd3'; property color primaryContainer: '#424a51'
        property color textMain: 'white'; property color textSub: '#acadb3'; property color outlineVar: '#333d51'
        property var palette: ({m3onPrimary: '#242222'}) }''',
    'Colours': s + '''QtObject { property var palette: ({m3onSurface: '#eef4ff', m3onSurfaceVariant: '#bbc3cf', m3primary: '#c4d1ed'})
        property var tPalette: ({m3surfaceContainer: '#303948'}) }''',
})
module('qs.modules.aetherbar', {'Chip': '', 'WorkspaceChip': '',
    'AetherBarConfig': s + 'QtObject { property bool wsNumbers: true; property int workspaces: 5 }'})
module('qs.modules.background', {'Wallpaper': '', 'WorkspaceAppearance': '',
    'LegacyWallpaper': q + "Rectangle { required property var shellScreen; property bool ready: true; color: '#363a45' }"})
sources = ['modules/background/Wallpaper.qml', 'modules/background/WorkspaceAppearance.qml', 'services/workspaceAppearancePolicy.js',
    'services/WorkspaceProfiles.qml', 'services/ShellState.qml', 'components/ScreenState.qml', 'modules/aetherbar/Chip.qml',
    'modules/aetherbar/WorkspaceChip.qml', 'components/controls/SearchBar.qml', 'components/controls/TextFieldBase.qml']
source_hashes = {}
for source in sources:
    data = (repo / 'shell' / source).read_bytes()
    dst = imports / 'qs' / source
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_bytes(data)
    source_hashes[source] = hashlib.sha256(data).hexdigest()
    assert dst.read_bytes() == data

shutil.copyfile(repo / 'tests/workspace-appearance/Fixture.qml', out / 'Fixture.qml')
critical = []
qInstallMessageHandler(lambda _, context, msg: critical.append(msg))
app = QGuiApplication([])
assert app.platformName() == 'offscreen', app.platformName()
for name, color in [('a.png', '#325641'), ('b.png', '#673c51')]:
    image = QImage(640, 360, QImage.Format.Format_RGB32)
    image.fill(QColor(color))
    assert image.save(str(out / name))
view = QQuickView()
view.engine().addImportPath(str(imports))
view.rootContext().setContextProperty('fixtureJson', json.dumps({'version': 1, 'enabled': True,
    'profiles': {'a': {'image': 'C:/Fixture/a.png', 'accent': '#e3f3bb'}, 'b': {'image': 'D:/Fixture/b.png', 'accent': '#402450'}},
    'defaults': {'wallpaper': 'a', 'palette': 'b'},
    'groups': {'1-3': {'wallpaper': 'a', 'palette': 'a'}, '4-5': {'wallpaper': 'b', 'palette': 'b'}}}))
view.setSource(QUrl.fromLocalFile(str(out / 'Fixture.qml')))
assert view.status() == QQuickView.Status.Ready, '\n'.join(e.toString() for e in view.errors())
view.show()
view.requestActivate()
root = view.rootObject()


def state():
    return json.loads(root.snapshot())


def until(test, label):
    end = time.monotonic() + 3
    while not test(state()):
        assert time.monotonic() < end, (label, state(), critical)
        QTest.qWait(4)
    return state()


def frame(name):
    QTest.qWait(30)
    image = view.grabWindow()
    assert not image.isNull()
    assert image.save(str(out / (name + '.png')))
    return image


start = until(lambda v: v['owner'] and v['base'].endswith('a.png') and not v['running'], 'west ready')
assert start['sourcePixels'] == [320, 180], start  # both fixture files are 640x360
until(lambda v: v['east'] == '#e3f3bb', 'peer ready')
root.focusSearch()
QTest.keyClick(view, Qt.Key.Key_X)
assert state()['searchFocused'] and state()['searchText'] == 'x', state()
first = frame('01-forest')
assert first.pixelColor(280, 90).name() == '#325641'
peer_start = state()['peerNotices']


def assert_inherited_pill(sample, active_id):
    assert (sample['activeId'], sample['west'], sample['westInk']) == (active_id, '#bbccd3', '#242222'), sample


root.setProperty('quick', True)
root.setProperty('westModelOverride', 11)
root.selectSlots(4, 1)
appearance_first = until(lambda v: not v['running'] and v['base'].endswith('b.png'), 'appearance advanced with model held')
split_frame = frame('projection-appearance-first')
assert appearance_first['search'] == '#402450' and split_frame.pixelColor(280, 90).name() == '#673c51', appearance_first
assert_inherited_pill(appearance_first, 11)
assert split_frame.pixelColor(31, 25).name() == '#bbccd3'
assert first.copy(320, 0, 320, 180) == split_frame.copy(320, 0, 320, 180), 'split projection changed peer pixels'

# The slot suffix alone is not a workspace identity, and the global fallback is not local.
root.setProperty('westModelOverride', 24)
assert_inherited_pill(state(), 24)
root.setProperty('westModelOverride', 0)
assert_inherited_pill(state(), 14)
root.setProperty('westUsingWm', False)
root.setProperty('westModelOverride', 14)
assert_inherited_pill(state(), 14)
root.setProperty('westUsingWm', True)
assert (state()['west'], state()['westInk']) == ('#402450', '#ffffff'), state()

root.setProperty('westModelOverride', 11)
model_first = state()
assert model_first['search'] == '#402450' and model_first['base'].endswith('b.png'), model_first
assert_inherited_pill(model_first, 11)
root.selectSlots(1, 1)
until(lambda v: not v['running'] and v['base'].endswith('a.png'), 'appearance caught up to model')
assert (state()['west'], state()['westInk']) == ('#e3f3bb', '#000000'), state()
assert state()['peerNotices'] == peer_start, state()
root.setProperty('westModelOverride', -1)
root.setProperty('quick', False)

root.selectSlots(4, 4 if args.broadcast_control else 1)
initial = state()
assert initial['search'] == '#e3f3bb' and initial['base'].endswith('a.png') and initial['pending'] and not initial['running'], initial
assert_inherited_pill(initial, 14)
mid = until(lambda v: .12 < v['progress'] < .75, 'painted midpoint')
assert mid['west'] not in ['#e3f3bb', '#402450'] and mid['west'] == mid['search'], mid
assert mid['peerNotices'] == peer_start, ('peer was notified', mid)
root.selectSlots(1, 1)
reversed_at = state()
assert abs(mid['progress'] - reversed_at['progress']) < 0.001, (mid, reversed_at)
assert (reversed_at['west'], reversed_at['westInk']) == (mid['west'], mid['westInk']), (mid, reversed_at)
until(lambda v: not v['running'] and v['base'].endswith('a.png'), 'continuous reversal')
root.selectSlots(4, 1)
four = until(lambda v: not v['running'] and v['base'].endswith('b.png'), 'second group ready')
assert four['west'] == '#402450' and four['westInk'] == '#ffffff' and four['search'] == '#402450'
second = frame('02-dusk')
assert second.pixelColor(280, 90).name() == '#673c51'
assert first.copy(320, 0, 320, 180) == second.copy(320, 0, 320, 180), 'peer pixel change'
root.selectSlots(5, 1)
QTest.qWait(40)
same = state()
assert same['leftNotices'] == four['leftNotices'] and not same['pending']
assert same['peerNotices'] == peer_start
assert same['searchFocused'] and same['searchText'] == 'x'
root.selectSlots(1, 1)
until(lambda v: not v['running'] and v['base'].endswith('a.png'), 'first group again')
root.setProperty('missing', True)
root.selectSlots(4, 1)
missing = until(lambda v: not v['pending'] and not v['running'], 'failed decode released')
assert missing['base'].endswith('a.png') and missing['search'] == '#e3f3bb', missing
assert_inherited_pill(missing, 14)
assert frame('03-missing').pixelColor(280, 90).name() == '#325641'
root.setProperty('missing', False)
root.selectSlots(1, 1)
root.selectSlots(4, 1)
root.setProperty('attached', False)
QTest.qWait(250)
detached = state()
assert detached['base'] == '' and detached['identity'] == '' and not detached['owner'] and not detached['pending'], detached
root.setProperty('attached', True)
root.setProperty('quick', True)
quick = until(lambda v: not v['running'] and v['base'].endswith('b.png'), 'reattach latest still reduced motion')
assert quick['owner']
root.setProperty('mirrored', True)
until(lambda v: v['base'] == '' and v['identity'] == '', 'ambiguous target retired')
root.setProperty('mirrored', False)
until(lambda v: v['base'].endswith('b.png'), 'exact target restored')
root.selectSlots(1, 1)
until(lambda v: v['base'].endswith('a.png') and v['west'] == '#e3f3bb', 'independent roles baseline')
root.holdWestPlate()
root.selectSlots(6, 1)  # same art, different fixed accent
palette_only = until(lambda v: v['west'] == '#402450', 'palette-only update')
assert palette_only['samePlate'] and palette_only['base'].endswith('a.png'), palette_only
root.selectSlots(4, 1)  # same accent, different still
same_palette_pending = state()
assert same_palette_pending['pending'] and same_palette_pending['samePlate'] and same_palette_pending['west'] == '#402450', same_palette_pending
art_only = until(lambda v: v['base'].endswith('b.png'), 'wallpaper-only update')
assert art_only['west'] == palette_only['west'] and not art_only['samePlate'], art_only
root.setProperty('quick', False)
root.optOut()
optout = state()
assert optout['identity'] == art_only['identity'] and optout['base'].endswith('b.png'), ('same-display opt-out', optout)
until(lambda v: not v['running'] and v['base'] == '' and v['west'] != art_only['west'], 'opt-out inherited')
root.optIn()
until(lambda v: not v['running'] and v['base'].endswith('b.png'), 'opt-in latest still')
root.setProperty('connected', False)
until(lambda v: v['base'] == '' and v['identity'] == '', 'disconnected WM inert')
assert frame('04-inherited').pixelColor(280, 90).name() == '#363a45'
errors = [msg for msg in critical if any(tag in msg for tag in ['TypeError', 'ReferenceError', 'Cannot assign', 'Binding loop'])]
assert not errors, errors
receipt = dict(qt=qVersion(), qpa=app.platformName(), source_hashes=source_hashes,
    mid=mid, reversal=reversed_at, peer_notices=0, peer_pixels='identical', same_group='no progress updates',
    appearance_first=appearance_first, model_first=model_first, pending_decode=initial, failed_decode=missing,
    scaled_source_pixels=start['sourcePixels'], palette_only='same Image object', art_only='same accent',
    fallback='last good on error; inherited on unplug, ambiguity or disconnect', headless=True, qt_log=critical)
(out / 'result.json').write_text(json.dumps(receipt, indent=2) + '\n')
print(json.dumps({k: receipt[k] for k in ['qt', 'qpa', 'peer_pixels', 'same_group', 'fallback']}, indent=2))

if args.capture_motion:
    root.selectSlots(1, 1)
    root.setProperty('quick', False)
    root.setProperty('connected', True)
    until(lambda v: not v['running'] and v['base'].endswith('a.png') and v['east'] == '#e3f3bb', 'clip ready')
    motion = out / 'motion'
    motion.mkdir()
    colors = set()
    for index in range(60):
        if index == 8:
            root.selectSlots(4, 1)
        if index == 30:
            root.selectSlots(5, 1)
        if index == 38:
            root.selectSlots(1, 1)
        QTest.qWait(17)
        capture = view.grabWindow()
        colors.add(capture.pixelColor(280, 90).name())
        assert capture.save(str(motion / f'{index:03}.png'))
    assert {'#325641', '#673c51'}.issubset(colors) and len(colors) > 5, colors
