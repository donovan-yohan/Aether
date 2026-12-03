import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const read = path => readFileSync(new URL(`../../shell/${path}`, import.meta.url), 'utf8').replace(/\r\n/g, '\n');
const shortcuts = read('daemons/Shortcuts.qml');
const hypr = read('services/Hypr.qml');
const stateSource = read('services/ShellState.qml');

function body(source, declaration, indent = 4, optional = false) {
    const pad = ' '.repeat(indent);
    const code = source.match(new RegExp(`^${pad}${declaration} \\{\\n([\\s\\S]*?)^${pad}\\}`, 'm'))?.[1];
    if (!optional)
        assert.ok(code, `Missing body: ${declaration}`);
    return code;
}

const launcher = shortcuts.match(/^    CustomShortcut \{(?:(?!^    \})[\s\S])*?^        name: "launcher"\n[\s\S]*?^    \}/m)?.[0];
const ipc = shortcuts.match(/^    IpcHandler \{(?:(?!^    \})[\s\S])*?^        target: "drawers"\n^    \}/m)?.[0];
assert.ok(launcher && ipc);
const released = new Function('root', 'ShellState', 'WinSettings', body(launcher, 'onReleased:', 8));
const toggle = new Function('drawer', 'root', 'ShellState', 'WinSettings', 'list', body(ipc, 'function toggle\\(drawer: string\\): void', 8));
const list = new Function('ShellState', body(ipc, 'function list\\(\\): string', 8));
const launcherTarget = new Function('states', 'QW', 'Hypr', 'forScreen', 'forActive', body(stateSource, 'function launcherTarget\\(\\): ScreenState'));
const forScreen = new Function('states', 'screen', body(stateSource, 'function forScreen\\(screen: ShellScreen\\): ScreenState'));
const active = new Function('states', 'Hypr', body(stateSource, 'function forActive\\(\\): ScreenState'));
const fullscreen = new Function('workspace', 'monitor', 'Qt', 'root', body(hypr, 'function hasFullscreenOn\\([^\\n]*\\): bool'));
const [ , shortcutBinding ] = shortcuts.match(/^    readonly property bool hasFullscreen: (.+)$/m);
const focusedFullscreen = new Function('Hypr', `return ${shortcutBinding};`);
const selected = body(hypr, 'function hasFullscreenOnSelectedWorkspace\\([^\\n]*\\): bool', 4, true);
const launcherToggle = body(shortcuts, 'function toggleLauncher\\([^\\n]*\\): void', 4, true);

function workspace(name = 'normal') {
    return { name, toplevels: { values: [] } };
}

function fixture(os = 'windows') {
    const monitors = ['focused', 'cursor'].map(name => ({ name, activeWorkspace: workspace(), lastIpcObject: { specialWorkspace: { name: '' } } }));
    const [focused, pointed] = monitors;
    const [focusState, cursorState] = monitors.map(monitor => ({ modelData: { name: monitor.name, monitor }, launcher: false }));
    const states = { instances: [focusState, cursorState] };
    const Hypr = {
        focusedMonitor: focused, focusedWorkspace: focused.activeWorkspace,
        toplevels: { values: [] }, workspaces: { values: [] }, monitorFor: screen => screen?.monitor ?? null,
    };
    Hypr.hasFullscreenOn = (ws, monitor) => fullscreen(ws, monitor, { platform: { os } }, Hypr);
    if (selected) {
        const selectedWorkspace = new Function('monitor', 'root', selected);
        Hypr.hasFullscreenOnSelectedWorkspace = monitor => selectedWorkspace(monitor, Hypr);
    }
    const ShellState = {
        forActive: () => active(states, Hypr),
        launcherTarget: () => launcherTarget(states, { Input: { cursorScreen: () => cursorState.modelData } }, Hypr,
            screen => forScreen(states, screen), ShellState.forActive),
    };
    const commands = [];
    const WinSettings = { distroMode: false, distroCommand: command => commands.push(command) };
    const root = { launcherInterrupted: false, get hasFullscreen() { return focusedFullscreen(Hypr); } };
    if (launcherToggle) {
        const apply = new Function('ShellState', 'Hypr', launcherToggle);
        root.toggleLauncher = () => apply(ShellState, Hypr);
    }
    return {
        focusState, cursorState, focused, pointed, states, root, WinSettings, commands,
        fullscreenOn(monitor, ws = monitor.activeWorkspace, workspaceFallback = false) {
            const w = { monitor, workspace: ws, lastIpcObject: { fullscreen: 2, visibleFullscreen: true, workspaceFallback } };
            ws.toplevels.values.push(w);
            Hypr.toplevels.values.push(w);
        },
        specialOn(monitor) {
            const ws = workspace('special:tools');
            monitor.lastIpcObject.specialWorkspace.name = ws.name;
            Hypr.workspaces.values.push(ws);
            return ws;
        },
        hotkey: () => released(root, ShellState, WinSettings),
        ipc: () => toggle('launcher', root, ShellState, WinSettings, () => list(ShellState)),
    };
}

for (const method of ['hotkey', 'ipc']) {
    test(`${method} opens on a clear cursor screen despite focused fullscreen`, () => {
        const f = fixture();
        f.fullscreenOn(f.focused);
        f[method]();
        assert.equal(f.cursorState.launcher, true);
        assert.equal(f.focusState.launcher, false);
    });

    test(`${method} refuses a fullscreen cursor screen despite clear focus`, () => {
        const f = fixture();
        f.fullscreenOn(f.pointed, f.focused.activeWorkspace, true);
        f[method]();
        assert.equal(f.cursorState.launcher, false);
        assert.equal(f.focusState.launcher, false);
    });

    test(`${method} closes an open launcher before considering fullscreen or cursor position`, () => {
        const f = fixture();
        f.fullscreenOn(f.focused);
        f.focusState.launcher = true;
        f[method]();
        assert.equal(f.focusState.launcher, false);
        assert.equal(f.cursorState.launcher, false);
    });

    test(`${method} uses the cursor monitor's visible special workspace on Wayland`, () => {
        const f = fixture('linux');
        const special = f.specialOn(f.pointed);
        f.fullscreenOn(f.pointed, special);
        f[method]();
        assert.equal(f.cursorState.launcher, false);
        special.toplevels.values = [];
        f.fullscreenOn(f.pointed);
        f[method]();
        assert.equal(f.cursorState.launcher, true);
    });

    test(`${method} is inert when no screen state exists`, () => {
        const f = fixture();
        f.states.instances = [];
        assert.doesNotThrow(f[method]);
        assert.equal(f.commands.length, 0);
    });
}

test('interrupted launcher release resets the interruption without opening or closing', () => {
    const f = fixture();
    f.focusState.launcher = true;
    f.root.launcherInterrupted = true;
    f.hotkey();
    assert.equal(f.root.launcherInterrupted, false);
    assert.equal(f.focusState.launcher, true);
    assert.equal(f.cursorState.launcher, false);
});

test('distro overview preserves distinct hotkey and IPC routing', () => {
    const f = fixture();
    f.WinSettings.distroMode = true;
    f.hotkey();
    f.fullscreenOn(f.focused);
    f.hotkey();
    f.ipc();
    assert.deepEqual(f.commands, ['overview', 'overview']);
    assert.equal(f.cursorState.launcher, false);
});
