"""Exercise real Qt still decoding and the exact legacy/appearance handoff owners."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
from time import monotonic

os.environ.setdefault('QT_QPA_PLATFORM', 'offscreen')
os.environ.setdefault('QT_QUICK_BACKEND', 'software')
from PySide6.QtCore import QRect, QUrl, qVersion, qInstallMessageHandler
from PySide6.QtGui import QColor, QGuiApplication, QImage, QPainter
from PySide6.QtQml import QQmlComponent
from PySide6.QtQuick import QQuickView
from PySide6.QtTest import QTest

parser = argparse.ArgumentParser()
parser.add_argument('output', type=Path)
parser.add_argument('case', choices=['decode', 'handoff', 'fade'])
args = parser.parse_args()
repo = Path(__file__).resolve().parents[2]
out = args.output.resolve()
out.mkdir(parents=True)
imports = out / 'imports'
module = out / 'modules/background'
module.mkdir(parents=True)
(out / 'services').mkdir()
files = ['modules/background/WorkspaceAppearance.qml', 'modules/background/LegacyWallpaper.qml',
         'services/workspaceAppearancePolicy.js']
pins = {}
for name in files:
    contents = (repo / 'shell' / name).read_bytes()
    (out / name).write_bytes(contents)
    pins[name] = sha256(contents).hexdigest()


def stub(uri, definitions):
    path = imports / uri.replace('.', '/')
    path.mkdir(parents=True)
    entries = [f'module {uri}']
    for name, qml in definitions.items():
        (path / (name + '.qml')).write_text(qml)
        singleton = 'singleton ' if qml.startswith('pragma Singleton') else ''
        entries.append(f'{singleton}{name} 1.0 {name}.qml')
    (path / 'qmldir').write_text('\n'.join(entries) + '\n')


q = 'import QtQuick\n'
s = 'pragma Singleton\n' + q
stub('Caelestia.Config', {'Tokens': s + '''QtObject {
    property var spacing: ({largeIncreased: 20, small: 4})
    property var padding: ({extraLargeIncreased: 20, small: 4})
    property var rounding: ({full: 20})
    property var font: ({icon: {builders: {extraLarge: {scale: _ => ({build: () => ({})})}}},
       body: {large: Qt.font({}), builders: {large: {size: _ => ({weight: _ => ({build: () => Qt.font({})})})}}}})
}'''})
stub('Caelestia.I18n', {'Tr': s + 'QtObject { function tr(text) { return text; } }'})
stub('qs.components', {'StyledRect': q + 'Rectangle {}', 'StyledText': q + 'Text {}',
    'MaterialIcon': q + 'Text { property var fontStyle }',
    'StateLayer': q + 'Rectangle { signal clicked() }'})
stub('qs.components.filedialog', {'FileDialog': q + '''Item {
    property string title; property string filterLabel; property var filters;
    signal accepted(string path); function open() {}
}'''})
stub('qs.components.widgets', {'WallpaperImpl': q + '''Rectangle {
    property string source
    readonly property bool ready: !source || legacyIo.ready
    color: !legacyIo.ready || !source ? 'transparent'
        : source === 'screen-one' ? '#2c7152' : legacyIo.paint
}'''})
stub('qs.modules.aetherbar', {'AetherBarConfig': s + '''QtObject {
    readonly property bool perScreenWalls: true
    function screenWall(name, workspace) {
        return name === 'fixture' && workspace === 1 ? legacyIo.screenSource : '';
    }
}'''})
stub('qs.services', {'Colours': s + '''QtObject {
    property var palette: ({m3surfaceContainer: '#34384d', m3onSurfaceVariant: '#aaaaaa',
        m3primary: '#aaaaff', m3onPrimary: '#000000'})
}''', 'Hypr': s + 'QtObject { function monitorFor(screen) { return screen; } }',
    'Wallpapers': s + '''QtObject {
        readonly property string current: legacyIo.source
        readonly property bool showPreview: legacyIo.preview
        function setWallpaper(path) { legacyIo.writes++; }
    }'''})
stub('qs.utils', {'Images': s + 'QtObject { property var validImageExtensions: [] }'})

qml = module / 'RepairFixture.qml'
qml.write_text('''import QtQuick
Rectangle {
    id: fixture
    width: 500; height: 500; color: 'black'
    property bool attached: true

    property string desired: ''
    property string identity: 'del1234-fixture'
    property real decodeDpr: 4
    property int ownerWidth: 480
    property int ownerHeight: 500

    function holdMidpoint() {
        const animation = owner.resources.find(item => item.property === '_progress');
        animation.pause();
        owner._progress = 0.5;
    }
    function resumeFade() { owner.resources.find(item => item.property === '_progress').resume(); }
    function status() {
        const live = owner._base.plate?.children[0];
        return JSON.stringify({base: owner._base.choice.art.split('/').pop(),
            pending: owner._next?.choice.art.split('/').pop() ?? null,
            fading: owner._inFlight, progress: owner._progress, accent: owner.hasAccent,
            decoded: live ? [live.implicitWidth, live.implicitHeight] : null,
            requested: live ? [live.sourceSize.width, live.sourceSize.height] : null});
    }
    WorkspaceAppearance {
        id: owner
        width: fixture.ownerWidth; height: fixture.ownerHeight
        motionScale: 1; pixelRatio: fixture.decodeDpr
        route: !fixture.attached ? null : ({identity: fixture.identity, profile: {
            art: fixture.desired ? Qt.resolvedUrl(fixture.desired + '.png').toString() : '',
            accent: fixture.desired ? '#f4ba69' : ''}})
        inheritedRenderer: LegacyWallpaper { shellScreen: ({name: 'fixture', activeWorkspace: {id: 1}}) }
    }
}''')
# The legacy IO stub is an imported component, so pass one live context object to it.
app = QGuiApplication([])
messages = []
qInstallMessageHandler(lambda _, context, msg: messages.append(msg))
for key, rgb, size in [('wide', '#942833', (4096, 1024)), ('tall', '#348d75', (800, 2800)),
                       ('dense@2x', '#c69127', (4096, 1024)), ('auto@2x', '#8268a2', (4096, 1024)),
                       ('invalid@0x', '#efd453', (4096, 1024)), ('thin', '#942833', (8192, 1))]:
    image = QImage(*size, QImage.Format.Format_RGB32)
    image.fill(QColor(rgb))
    painter = QPainter(image)
    across = size[0] > size[1]
    side = (size[0] if across else size[1]) // 3
    painter.fillRect(QRect(0, 0, side if across else size[0], size[1] if across else side), QColor('#125276'))
    painter.fillRect(QRect(2 * side if across else 0, 0 if across else 2 * side, size[0], size[1]), QColor('#b22b71'))
    painter.end()
    assert image.save(str(module / (key + '.png')))
if args.case == 'fade':
    # One half is opaque white and the other transparent, so both backing and
    # group opacity are observable against a white inherited wallpaper.
    image = QImage(128, 128, QImage.Format.Format_ARGB32)
    image.fill(QColor('transparent'))
    painter = QPainter(image)
    painter.fillRect(QRect(0, 0, 64, 128), QColor('white'))
    painter.end()
    assert image.save(str(module / 'alpha.png'))
view = QQuickView()
view.engine().addImportPath(str(imports))
io_component = QQmlComponent(view.engine())
io_component.setData(b'''import QtQuick
QtObject {
    property string source: "inherited-global"
    property string screenSource: ""
    property bool preview: false
    property bool ready: true
    property color paint: "#627498"
    property int writes: 0
}''', QUrl())
legacy_io = io_component.create()
view.rootContext().setContextProperty('legacyIo', legacy_io)
view.setSource(QUrl.fromLocalFile(str(qml)))
assert view.status() == QQuickView.Status.Ready, (view.errors(), messages)
view.show()
root = view.rootObject()


def state():
    return json.loads(root.status())


def wait(check, label, limit=3):
    end = monotonic() + limit
    while not check(state()):
        assert monotonic() < end, (label, state(), messages)
        QTest.qWait(4)
    return state()


def set_(key, value):
    if key == 'legacyAvailable':
        assert legacy_io.setProperty('ready', value)
    else:
        assert root.setProperty(key, value)


def settled(name):
    return wait(lambda r: r['base'] == (name + '.png' if name else '') and not r['fading'] and r['pending'] is None,
                'settled ' + name)


def frame(name, xy=((65, 100),)):
    QTest.qWait(30)
    image = view.grabWindow()
    assert not image.isNull() and image.save(str(out / (name + '.png')))
    # Software grabWindow's image may not carry the window DPR as metadata.
    return [image.pixelColor(round(x * image.width() / view.width()),
                             round(y * image.height() / view.height())).name() for x, y in xy]


samples = {}
if args.case == 'decode':
    actual_dpr = view.devicePixelRatio()
    cases = [('wide', 360, 480, 4, 1, '#942833'), ('tall', 480, 260, 2.5, 1, '#348d75'),
             ('dense@2x', 360, 480, 4, 2, '#c69127')]
    if actual_dpr > 1:
        cases.append(('auto', 360, 480, actual_dpr, 2, '#8268a2'))
    for key, w, h, dpr, asset_dpr, color in cases:
        set_('ownerWidth', w)
        set_('ownerHeight', h)
        set_('decodeDpr', dpr)
        set_('desired', key)
        current = settled(key)
        decoded = [round(d * asset_dpr) for d in current['decoded']]
        assert all(0 < d <= 1920 for d in decoded) and decoded[0] * decoded[1] <= 1920 ** 2, (key, decoded, current)
        source_aspect = (800 / 2800) if key == 'tall' else 4
        assert abs(decoded[0] - source_aspect * decoded[1]) < 4, (key, decoded)
        xy = ((8, 8), (w - 8, 8), (8, h - 8), (w - 8, h - 8))
        assert frame('decode-' + key, xy) == [color] * 4, (key, 'cover framing or clipping changed')
        assert frame('clip-' + key, ((w + 5, h + 5),)) == ['#000000']
        samples[key] = dict(decoded=decoded, requested=current['requested'], simulatedDisplayDpr=dpr)
    incumbent = state()['base']
    set_('desired', 'invalid@0x')
    QTest.qWait(250)
    assert state()['base'] == incumbent and state()['pending'] is None, state()
    set_('desired', 'thin')
    result = wait(lambda r: r['pending'] is None and not r['fading'], 'extreme-aspect result')
    if result['base'] == 'thin.png':
        assert all(0 < d <= 1920 for d in result['decoded']), result
    else:
        assert result['base'] == incumbent, result
    samples['thin'] = result['decoded'] if result['base'] == 'thin.png' else 'refused; incumbent retained'
elif args.case == 'fade':
    assert legacy_io.setProperty('paint', QColor('white'))
    xy = ((100, 250), (380, 250))
    assert frame('inherited-white', xy) == ['#ffffff', '#ffffff']
    for name, endpoint in [('alpha', ['#ffffff', '#000000']), ('', ['#ffffff', '#ffffff'])]:
        phase = 'incoming' if name else 'outgoing'
        set_('desired', name)
        wait(lambda r: r['fading'] and 0 < r['progress'] < 1, phase)
        root.holdMidpoint()
        colors = frame(phase + '-midpoint', xy)
        assert state()['progress'] == 0.5
        assert colors[0] == '#ffffff' and colors[1] in ('#7f7f7f', '#808080'), (phase, colors)
        samples[phase] = colors
        root.resumeFade()
        settled(name)
        assert frame(phase + '-endpoint', xy) == endpoint
else:
    assert frame('inherited-global') == ['#627498']
    assert legacy_io.setProperty('screenSource', 'screen-one')
    assert frame('inherited-screen') == ['#2c7152']
    assert legacy_io.setProperty('preview', True)
    assert frame('inherited-preview') == ['#627498']
    assert legacy_io.setProperty('preview', False)
    assert frame('inherited-screen-again') == ['#2c7152']
    assert legacy_io.setProperty('screenSource', '')
    set_('desired', 'wide')
    settled('wide')
    set_('desired', 'absent')
    QTest.qWait(180)
    assert state()['base'] == 'wide.png' and state()['accent'] and state()['pending'] is None, state()
    set_('desired', 'tall')
    wait(lambda r: r['fading'] and .1 < r['progress'] < .65, 'actual painted pair')
    set_('ownerWidth', 260)
    set_('decodeDpr', 2.5)
    set_('legacyAvailable', False)
    set_('desired', '')
    assert state()['pending'] == 'tall.png', state()
    wait(lambda r: r['base'] == 'tall.png' and not r['fading'] and r['pending'] == '', 'newest third after resize')
    assert frame('cold-same-display') == ['#348d75'] and state()['accent'], state()
    set_('legacyAvailable', True)
    assert not settled('')['accent'] and frame('healthy-inherit') == ['#627498']
    set_('desired', 'wide')
    settled('wide')
    set_('legacyAvailable', False)
    set_('desired', '')
    started = monotonic()
    terminal = wait(lambda r: r['base'] == '' and not r['fading'] and r['pending'] is None,
                    'broken inherited asset did not reach terminal fallback')
    samples['terminal_seconds'] = monotonic() - started
    assert not terminal['accent'] and frame('failed-inherit') == ['#34384d'], terminal
    set_('legacyAvailable', True)
    assert frame('late-inherited-ready') == ['#627498']
    for kind in ['detach', 'different-identity']:
        set_('desired', 'wide')
        settled('wide')
        set_('legacyAvailable', False)
        if kind == 'detach':
            set_('attached', False)
        else:
            set_('desired', 'absent')
            set_('identity', 'other-display')
        assert not state()['accent'] and state()['base'] == '', state()
        assert frame(kind) == ['#34384d'], (kind, state())
        set_('attached', True)
        set_('identity', 'del1234-fixture')
    assert legacy_io.property('writes') == 0
non_fixture_errors = [m for m in messages if any(s in m for s in ('ReferenceError', 'TypeError', 'Binding loop', 'Cannot assign'))]
assert not non_fixture_errors, non_fixture_errors
result = dict(qt=qVersion(), qpa=app.platformName(), windowDpr=view.devicePixelRatio(),
              case=args.case, samples=samples, source_hashes=pins, messages=messages)
(out / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
print(json.dumps(result, indent=2))
