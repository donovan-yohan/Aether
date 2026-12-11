import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const read = path => readFileSync(new URL(`../../shell/${path}`, import.meta.url), 'utf8').replace(/\r\n/g, '\n');
const bar = read('modules/bar/components/workspaces/Workspaces.qml');
const chip = read('modules/aetherbar/WorkspaceChip.qml');
const hypr = read('services/Hypr.qml');
const fn = name => hypr.match(new RegExp(`^    function ${name}\\(([^\\n]*)\\): \\w+ \\{\\n([\\s\\S]*?)^    \\}`, 'm'));
const clickBar = new Function('event', 'workspaces', 'root', 'Hypr', bar.match(/onClicked: event => \{\n([\s\S]*?)^            \}/m)[1].replace(' as Workspace', ''));
const clickChip = new Function('cell', 'wsChip', 'Hypr', chip.match(/onClicked: (.+)/)[1]);
const wheelChip = new Function('e', 'wsChip', 'Hypr', chip.match(/onWheel: e => \{\n([\s\S]*?)^    \}/m)[1]);
const stockBase = new Function('Config', 'activeWsId', 'shown', 'panelGroup', bar.match(/property int groupOffset: \{\n([\s\S]*?)^    \}/m)[1]);
const stockIds = new Function('Config', 'panelGroup', 'shown', 'panelRoute', 'activeWsId', 'root', 'Hypr', 'GlobalConfig', 'CUtils', bar.match(/property var wsIds: \{\n([\s\S]*?)^    \}/m)[1]);
const chipBase = new Function('activeId', 'count', 'panelGroup', `return ${chip.match(/property int base: (.+)/)[1]}`);
const chipCount = new Function('count', 'panelGroup', `return ${chip.match(/property int visibleCount: (.+)/)[1]}`);
const config = { bar: { workspaces: { showUnoccupied: true } } };
const lg = { source: '\\\\.\\DISPLAY1' };
const xp = { source: '\\\\.\\DISPLAY5' };
const missing = { source: '\\\\.\\DISPLAY8' };
const row = (name, deviceId, base, slot, capacity = 10) => ({
    name, activeWorkspaceId: base + slot, aetherWorkspacePanel: {deviceId, base, slot, capacity},
});
const lgRow = row('DISPLAY1', 'LG-fixture', 0, 1);
const xpRow = row('DISPLAY5', 'XP-fixture', 10, 1);
const lgLegacy = row('DISPLAY1', 'LG-fixture', 0, 11, 11);

function fixture({os = 'windows', connected = true, activeWsId = 11, rows = [lgRow, xpRow], usingLua = false} = {}) {
    const requests = [];
    const sink = request => requests.push(request);
    const Hyprland = { appearanceMonitors: rows, appearanceSource: screen => screen.source, wmConnected: () => connected };
    const Hypr = { activeWsId, dispatch: sink, monitorFor: screen => [lg, xp].includes(screen) ? screen : null };
    for (const name of ['panelWorkspace', 'panelWorkspaceGroup', 'focusWorkspace', 'focusPanelWorkspace', 'toggleSpecial']) {
        const [, signature, body] = fn(name);
        const params = signature.split(', ').map(parameter => parameter.split(':')[0]);
        const run = new Function(...params, 'dispatch', 'usingLua', 'Qt', 'Hyprland', 'root', body);
        Hypr[name] = (...inputs) => run(...inputs, sink, usingLua, { platform: { os } }, Hyprland, Hypr);
    }
    return { Hypr, Hyprland, requests };
}

function stockClick(Hypr, screen, ws, panelRoute = Hypr.panelWorkspace(screen)) {
    clickBar({ x: 1, y: 1 }, { itemAt: () => ws === undefined ? null : ({ ws }) }, { screen, panelRoute }, Hypr);
}

function chipLayout(Hypr, screen, count, activeId) {
    const panelRoute = Hypr.panelWorkspace(screen);
    const panelGroup = Hypr.panelWorkspaceGroup(panelRoute, count);
    return { screen, panelRoute, activeId, base: chipBase(activeId, count, panelGroup), visibleCount: chipCount(count, panelGroup) };
}

function chipClick(Hypr, chip, index) {
    const ws = chip.base + index + 1;
    clickChip({ ws, on: chip.activeId === ws }, chip, Hypr);
}

test('both strips start six XP-Pen dots at 11 even though LG has focus', () => {
    const { Hypr, requests } = fixture({ activeWsId: 1, rows: [xpRow, lgRow] });
    const group = Hypr.panelWorkspaceGroup(Hypr.panelWorkspace(xp), 6);
    const alternate = chipLayout(Hypr, xp, 6, 11);
    assert.deepEqual(stockIds(config, group, 6), [11, 12, 13, 14, 15, 16]);
    assert.equal(stockBase(config, 11, 6, group), 10);
    assert.deepEqual([alternate.base, alternate.visibleCount], [10, 6]);
    stockClick(Hypr, xp, 11);
    stockClick(Hypr, xp, 16);
    chipClick(Hypr, alternate, 0);
    chipClick(Hypr, alternate, 5);
    assert.deepEqual(requests, ['workspace panel:XP-fixture:1', 'workspace panel:XP-fixture:6', 'workspace panel:XP-fixture:1', 'workspace panel:XP-fixture:6']);
});

test('ordinary LG tile selects LG when XP-Pen owns focus', () => {
    const { Hypr, requests } = fixture();
    stockClick(Hypr, lg, 2);
    assert.deepEqual(requests, ['workspace panel:LG-fixture:2']);
});

test('stock and alternate bars distinguish collided LG and XP-Pen ID 11', () => {
    const { Hypr, requests } = fixture({ rows: [lgLegacy, xpRow] });
    const lgChip = chipLayout(Hypr, lg, 6, 11);
    const xpChip = chipLayout(Hypr, xp, 6, 11);
    assert.deepEqual([lgChip.base, lgChip.visibleCount], [6, 5]);
    stockClick(Hypr, lg, 11);
    stockClick(Hypr, xp, 11);
    chipClick(Hypr, lgChip, 4);
    chipClick(Hypr, xpChip, 0);
    assert.deepEqual(requests, ['workspace panel:LG-fixture:11', 'workspace panel:XP-fixture:1', 'workspace panel:LG-fixture:11', 'workspace panel:XP-fixture:1']);
});

test('occupied-only stock strip keeps the local active tile but never borrows foreign tiles', () => {
    const { Hypr, requests } = fixture({ rows: [lgLegacy, xpRow] });
    const panel = Hypr.panelWorkspace(lg);
    const occupied = (id, monitor) => ({id, monitor, toplevels: {values: [{}]}});
    Hypr.workspaces = {values: [occupied(7, lg), occupied(8, xp), occupied(11, xp), occupied(12, xp)]};
    Hypr.isToplevelIgnored = () => false;
    const cfg = {bar: {workspaces: {showUnoccupied: false, perMonitor: false}}};
    const ids = stockIds(cfg, null, 6, panel, 11, {monitor: lg}, Hypr, cfg,
        {clamp: (n, min, max) => Math.min(max, Math.max(min, n))});
    assert.deepEqual(ids, [7, 11]);
    stockClick(Hypr, lg, ids[1]);
    assert.deepEqual(requests, ['workspace panel:LG-fixture:11']);
});

test('alternate wheel stays within the panel group and the end of the ring', () => {
    const { Hypr, requests } = fixture({ rows: [lgRow, row('DISPLAY5', 'XP-fixture', 10, 10)] });
    const alternate = chipLayout(Hypr, xp, 6, 20);
    assert.deepEqual([alternate.base, alternate.visibleCount], [16, 4]);
    wheelChip({ angleDelta: { y: -120 } }, alternate, Hypr);
    wheelChip({ angleDelta: { y: 120 } }, alternate, Hypr);
    assert.deepEqual(requests, ['workspace panel:XP-fixture:9']);
});

test('a connected WM with missing, retired, duplicate or stale target data never falls back', () => {
    const { Hypr, Hyprland, requests } = fixture();
    stockClick(Hypr, missing, 2);
    stockClick(Hypr, null, 2);
    stockClick(Hypr, lg, undefined);
    stockClick(Hypr, xp, 10);
    stockClick(Hypr, xp, 21);
    chipClick(Hypr, chipLayout(Hypr, missing, 6, 1), 1);
    const previous = Hypr.panelWorkspace(lg);
    Hyprland.appearanceMonitors = [row('DISPLAY1', 'REPLACEMENT-fixture', 0, 1), xpRow];
    stockClick(Hypr, lg, 2, previous);
    Hyprland.appearanceMonitors = [lgRow, row('DISPLAY5', 'lg-fixture', 10, 1)];
    stockClick(Hypr, lg, 2);
    Hyprland.appearanceMonitors = [lgRow, row('display1', 'ANOTHER-fixture', 10, 1)];
    stockClick(Hypr, lg, 2);
    Hyprland.appearanceMonitors = [];
    stockClick(Hypr, lg, 1);
    assert.deepEqual(requests, []);
});

test('standalone Windows uses shared desktops and retains the stock active-tile toggle', () => {
    const { Hypr, requests } = fixture({ connected: false, rows: [], activeWsId: 1 });
    stockClick(Hypr, xp, 1);
    stockClick(Hypr, xp, 2);
    chipClick(Hypr, chipLayout(Hypr, xp, 6, 1), 0);
    chipClick(Hypr, chipLayout(Hypr, xp, 6, 1), 3);
    stockClick(Hypr, null, 2);
    stockClick(Hypr, missing, 2);
    assert.deepEqual(requests, ['togglespecialworkspace special', 'workspace desktop:2', 'workspace desktop:4']);
});

test('ordinary keyboard and Linux bar keep the existing numeric and special protocols', () => {
    const windows = fixture();
    windows.Hypr.focusWorkspace(2);
    assert.deepEqual(windows.requests, ['workspace 2']);
    const linux = fixture({ os: 'linux', activeWsId: 1, usingLua: true });
    stockClick(linux.Hypr, lg, 2);
    stockClick(linux.Hypr, xp, 1);
    chipClick(linux.Hypr, chipLayout(linux.Hypr, null, 6, 1), 3);
    assert.deepEqual(linux.requests, ['hl.dsp.focus({ workspace = "2" })', 'hl.dsp.workspace.toggle_special("special")', 'hl.dsp.focus({ workspace = "4" })']);
});
