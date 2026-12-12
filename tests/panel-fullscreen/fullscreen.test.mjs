import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const read = path => readFileSync(new URL(`../../shell/${path}`, import.meta.url), 'utf8').replace(/\r\n/g, '\n');
const drawers = read('modules/drawers/ContentWindow.qml');
const shortcuts = read('daemons/Shortcuts.qml');
const hypr = read('services/Hypr.qml');

function expression(source, name, type = 'bool') {
    const result = source.match(new RegExp(`^    readonly property ${type} ${name}: (.+)$`, 'm'));
    assert.ok(result, `Missing property: ${name}`);
    return result[1];
}

const helper = hypr.match(/^    function hasFullscreenOn\([^\n]*\): bool \{\n([\s\S]*?)^    \}/m);
assert.ok(helper, 'Missing fullscreen helper');
const hasFullscreenOn = new Function('workspace', 'monitor', 'Qt', 'root', helper[1]);
const drawerNormal = new Function('monitor', 'Hypr', `return ${expression(drawers, 'hasFullscreenOnNormalWs')};`);
const selected = hypr.match(/^    function hasFullscreenOnSelectedWorkspace\([^\n]*\): bool \{\n([\s\S]*?)^    \}/m);
assert.ok(selected, 'Missing selected workspace helper');
const hasFullscreenOnSelectedWorkspace = new Function('monitor', 'root', selected[1]);
const drawerCurrent = new Function('monitor', 'Hypr', `return ${expression(drawers, 'hasFullscreen')};`);
const shortcut = new Function('Hypr', `return ${expression(shortcuts, 'hasFullscreen')};`);

function workspace(windows = [], name = '1') {
    return { name, toplevels: { values: windows } };
}

function display() {
    return { activeWorkspace: workspace(), lastIpcObject: { specialWorkspace: { name: '' } } };
}

function windowOn(monitor, fullscreen = 2) {
    return { monitor, lastIpcObject: { fullscreen } };
}

function states(monitor, active = monitor?.activeWorkspace, specials = []) {
    const Hypr = { focusedMonitor: monitor, focusedWorkspace: active, workspaces: { values: specials } };
    Hypr.hasFullscreenOn = (ws, output) => hasFullscreenOn(ws, output, { platform: { os: 'linux' } }, Hypr);
    Hypr.hasFullscreenOnSelectedWorkspace = output => hasFullscreenOnSelectedWorkspace(output, Hypr);
    return [drawerNormal(monitor, Hypr), drawerCurrent(monitor, Hypr), shortcut(Hypr)];
}

test('a fullscreen window on another display cannot hide the focused bar or block its shortcuts', () => {
    const lampDisplay = display();
    const lamp = windowOn(lampDisplay);
    // The shell attaches the same unmanaged window to whichever workspace has focus.
    for (const focused of [display(), display()]) {
        focused.activeWorkspace = workspace([lamp, windowOn(focused, 0)]);
        assert.deepEqual(states(focused), [false, false, false]);
    }
});

test('the fullscreen window on this display still suppresses its own bar and shortcuts', () => {
    const local = display();
    local.activeWorkspace = workspace([windowOn(local, 3)]);
    assert.deepEqual(states(local), [true, true, true]);
});

test('maximized or unassigned windows do not suppress panels', () => {
    const local = display();
    local.activeWorkspace = workspace([windowOn(local, 1), windowOn(null)]);
    assert.deepEqual(states(local), [false, false, false]);
    assert.deepEqual(states(null, local.activeWorkspace), [false, false, false]);
});

test('the visible special workspace only counts fullscreen windows on its display', () => {
    const local = display();
    local.lastIpcObject.specialWorkspace.name = 'special:tools';
    local.activeWorkspace = workspace([windowOn(local)]);
    const specialWs = workspace([windowOn(display())], 'special:tools');
    assert.deepEqual(states(local, specialWs, [specialWs]), [true, false, false]);
    specialWs.toplevels.values.push(windowOn(local));
    assert.deepEqual(states(local, specialWs, [specialWs]), [true, true, true]);
    assert.deepEqual(states(local, null, []), [true, false, false]);
});

function windowsShell(windows, specials = []) {
    const Hypr = { toplevels: { values: windows }, workspaces: { values: specials } };
    Hypr.hasFullscreenOn = (ws, output) => hasFullscreenOn(ws, output, { platform: { os: 'windows' } }, Hypr);
    Hypr.hasFullscreenOnSelectedWorkspace = output => hasFullscreenOnSelectedWorkspace(output, Hypr);
    return {
        focus(monitor, ws = monitor.activeWorkspace) {
            Hypr.focusedMonitor = monitor;
            Hypr.focusedWorkspace = ws;
        },
        drawers(monitor) {
            return [drawerNormal(monitor, Hypr), drawerCurrent(monitor, Hypr)];
        },
        shortcut: () => shortcut(Hypr),
    };
}

function trackedWindow(monitor, workspace, fields = {}) {
    const lastIpcObject = { fullscreen: 2, visibleFullscreen: true, workspaceFallback: false, ...fields };
    const toplevel = { monitor, workspace, lastIpcObject };
    workspace?.toplevels.values.push(toplevel);
    return toplevel;
}

test('Windows fullscreen follows the individual surface when its fallback workspace follows focus', () => {
    const physical = display();
    const peer = display();
    const lamp = trackedWindow(physical, peer.activeWorkspace, { workspaceFallback: true, class: 'same-app' });
    const preferences = trackedWindow(peer, peer.activeWorkspace, { fullscreen: 0, visibleFullscreen: false, class: 'same-app' });
    const os = windowsShell([preferences, lamp]);

    os.focus(peer);
    assert.deepEqual(os.drawers(peer), [false, false]);
    assert.equal(os.shortcut(), false);
    assert.deepEqual(os.drawers(physical), [true, true]);

    os.focus(physical);
    peer.activeWorkspace.toplevels.values = [preferences];
    physical.activeWorkspace.toplevels.values = [lamp];
    lamp.workspace = physical.activeWorkspace;
    assert.deepEqual(os.drawers(physical), [true, true]);
    assert.deepEqual(os.drawers(peer), [false, false]);
    assert.equal(os.shortcut(), true);

    // A later move changes the physical owner before any fallback membership change.
    lamp.monitor = peer;
    assert.deepEqual(os.drawers(physical), [false, false]);
    assert.deepEqual(os.drawers(peer), [true, true]);
    assert.equal(os.shortcut(), false);
});

test('Windows restores the persistent bar after local fullscreen while a peer stays fullscreen', () => {
    const bar = read('modules/bar/BarWrapper.qml');
    const visible = new Function('fullscreen', 'disabled', 'Config', `return ${expression(bar, 'shouldBeVisible')};`);
    const zone = new Function('disabled', 'Config', 'contentWidth', `return ${expression(bar, 'exclusiveZone', 'int')};`);
    const config = { bar: { persistent: true }, border: { thickness: 2 } };
    const lg = display();
    const hyte = display();
    const game = trackedWindow(lg, lg.activeWorkspace);
    const lamp = trackedWindow(hyte, lg.activeWorkspace, { workspaceFallback: true });
    const os = windowsShell([game, lamp]);
    os.focus(lg);
    const state = monitor => [visible(os.drawers(monitor)[1], false, config), zone(false, config, 56)];
    assert.deepEqual(state(lg), [false, 56]);
    game.lastIpcObject = { ...game.lastIpcObject, visibleFullscreen: false };
    assert.deepEqual(state(lg), [true, 56]);
    assert.deepEqual(state(hyte), [false, 56]);
});

test('a tracked Windows HWND stops suppressing when its fullscreen surface is no longer visible', () => {
    const local = display();
    const surface = trackedWindow(local, local.activeWorkspace);
    const os = windowsShell([surface]);
    os.focus(local);
    assert.deepEqual(os.drawers(local), [true, true]);
    assert.equal(os.shortcut(), true);

    // A hidden or DWM-cloaked HWND can keep its fullscreen geometry and tracked membership.
    surface.lastIpcObject = { ...surface.lastIpcObject, visibleFullscreen: false };
    assert.deepEqual(os.drawers(local), [false, false]);
    assert.equal(os.shortcut(), false);

    surface.lastIpcObject = { ...surface.lastIpcObject, visibleFullscreen: true };
    assert.deepEqual(os.drawers(local), [true, true]);
    surface.lastIpcObject = { ...surface.lastIpcObject, fullscreen: 0, minimized: true, visibleFullscreen: false };
    assert.deepEqual(os.drawers(local), [false, false]);
    assert.equal(os.shortcut(), false);
});

test('Windows does not admit HWNDs assigned to an inactive workspace as unassigned surfaces', () => {
    const local = display();
    const peer = display();
    const surface = trackedWindow(local, peer.activeWorkspace, { workspaceFallback: true });
    const os = windowsShell([surface]);
    os.focus(peer);
    assert.deepEqual(os.drawers(local), [true, true]);

    // The effective workspace pointer can be identical when the WM first claims the HWND.
    surface.lastIpcObject = { ...surface.lastIpcObject, workspaceFallback: false };
    assert.deepEqual(os.drawers(local), [false, false]);
    assert.deepEqual(os.drawers(peer), [false, false]);
    assert.equal(os.shortcut(), false);

    local.activeWorkspace = surface.workspace;
    os.focus(local);
    assert.deepEqual(os.drawers(local), [true, true]);
    assert.equal(os.shortcut(), true);
});

test('Windows keeps active normal fullscreen separate from the selected special workspace', () => {
    const local = display();
    const specialWs = workspace([], 'special:tools');
    local.lastIpcObject.specialWorkspace.name = specialWs.name;
    const surface = trackedWindow(local, specialWs, { workspaceFallback: true });
    const windows = [surface];
    const os = windowsShell(windows, [specialWs]);
    os.focus(local, specialWs);
    assert.deepEqual(os.drawers(local), [true, false]);
    assert.equal(os.shortcut(), false);

    windows.push(trackedWindow(local, specialWs));
    assert.deepEqual(os.drawers(local), [true, true]);
    assert.equal(os.shortcut(), true);

    local.activeWorkspace = null;
    local.lastIpcObject.specialWorkspace.name = 'special:unresolved';
    assert.deepEqual(os.drawers(local), [true, false]);
});

test('Windows admits a visible unassigned fullscreen surface even without an active workspace', () => {
    const local = display();
    local.activeWorkspace = null;
    const surface = trackedWindow(local, null);
    const os = windowsShell([surface]);
    os.focus(local);
    // A known WM client with an unresolved assignment is not unassigned.
    assert.deepEqual(os.drawers(local), [false, false]);
    assert.equal(os.shortcut(), false);

    surface.lastIpcObject = { ...surface.lastIpcObject, workspaceFallback: true };
    assert.deepEqual(os.drawers(local), [true, true]);
    assert.equal(os.shortcut(), true);
});
