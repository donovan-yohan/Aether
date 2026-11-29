import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const read = path => readFileSync(new URL(`../../shell/${path}`, import.meta.url), 'utf8').replace(/\r\n/g, '\n');
const drawers = read('modules/drawers/ContentWindow.qml');
const shortcuts = read('daemons/Shortcuts.qml');
const hypr = read('services/Hypr.qml');

function expression(source, name) {
    const result = source.match(new RegExp(`^    readonly property bool ${name}: (.+)$`, 'm'));
    assert.ok(result, `Missing property: ${name}`);
    return result[1];
}

const helper = hypr.match(/^    function hasFullscreenOn\([^\n]*\): bool \{\n([\s\S]*?)^    \}/m);
const hasFullscreenOn = helper && new Function('workspace', 'monitor', helper[1]);
const drawerNormal = new Function('monitor', 'Hypr', `return ${expression(drawers, 'hasFullscreenOnNormalWs')};`);
const special = drawers.match(/^    readonly property bool hasFullscreen: \{\n([\s\S]*?)^    \}/m);
assert.ok(special, 'Missing special workspace binding');
const drawerCurrent = new Function('monitor', 'Hypr', 'hasSpecialWorkspace', 'hasFullscreenOnNormalWs', special[1]);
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
    const Hypr = { focusedMonitor: monitor, focusedWorkspace: active, workspaces: { values: specials }, hasFullscreenOn };
    const normal = drawerNormal(monitor, Hypr);
    return [normal, drawerCurrent(monitor, Hypr, !!monitor?.lastIpcObject.specialWorkspace.name, normal), shortcut(Hypr)];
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
