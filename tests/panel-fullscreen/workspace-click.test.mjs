import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const read = path => readFileSync(new URL(`../../shell/${path}`, import.meta.url), 'utf8').replace(/\r\n/g, '\n');
const bar = read('modules/bar/components/workspaces/Workspaces.qml');
const chip = read('modules/aetherbar/WorkspaceChip.qml');
const hypr = read('services/Hypr.qml');
const fn = name => hypr.match(new RegExp(`^    function ${name}\\([^\\n]*\\): void \\{\\n([\\s\\S]*?)^    \\}`, 'm'))?.[1];
const clickBar = new Function('event', 'workspaces', 'root', 'Hypr', bar.match(/onClicked: event => \{\n([\s\S]*?)^            \}/m)[1].replace(' as Workspace', ''));
const clickChip = new Function('cell', 'wsChip', 'Hypr', chip.match(/onClicked: (.+)/)[1]);
const wheelChip = new Function('e', 'wsChip', 'Hypr', chip.match(/onWheel: e => \{\n([\s\S]*?)^    \}/m)[1]);

function fixture(os, focused, activeWsId, usingLua = false) {
    const requests = [];
    const sink = request => requests.push(request);
    const Hypr = { focusedMonitor: focused, activeWsId, usingLua, dispatch: sink };
    for (const [name, arg] of [['focusWorkspace', 'ws'], ['focusPanelWorkspace', 'ws'], ['toggleSpecial', 'name']]) {
        const body = fn(name);
        if (body) {
            const run = new Function(arg, 'dispatch', 'usingLua', 'Qt', 'root', body);
            Hypr[name] = input => run(input, sink, usingLua, { platform: { os } }, Hypr);
        }
    }
    return { Hypr, requests };
}

function click(Hypr, monitor, ws) {
    clickBar({ x: 1, y: 1 }, { itemAt: () => ({ ws }) }, { monitor }, Hypr);
}

const lg = { activeWorkspace: { id: 1 } };
const xp = { activeWorkspace: { id: 11 } };

test('click on LG while XP-Pen is focused makes a single absolute selection', () => {
    const { Hypr, requests } = fixture('windows', xp, 11);
    click(Hypr, lg, 2);
    assert.deepEqual(requests, ['workspace id:2']);
});

test('secondary bar keeps its own ID, including an empty numbered slot', () => {
    const { Hypr, requests } = fixture('windows', lg, 1);
    click(Hypr, xp, 15);
    assert.deepEqual(requests, ['workspace id:15']);
});

test('an active tile only toggles special when it is on the focused bar', () => {
    const peer = fixture('windows', xp, 11);
    click(peer.Hypr, lg, 1);
    assert.deepEqual(peer.requests, ['workspace id:1']);
    const local = fixture('windows', lg, 1);
    click(local.Hypr, lg, 1);
    assert.deepEqual(local.requests, ['togglespecialworkspace special']);
});

test('missing screen mapping or tile does not dispatch', () => {
    const { Hypr, requests } = fixture('windows', xp, 11);
    click(Hypr, null, 2);
    click(Hypr, lg, undefined);
    assert.deepEqual(requests, []);
});

test('alternate Aether bar uses the same absolute selection', () => {
    const { Hypr, requests } = fixture('windows', xp, 11);
    clickChip({ on: false, ws: 3 }, { mon: lg }, Hypr);
    clickChip({ on: true, ws: 1 }, { mon: lg }, Hypr);
    clickChip({ on: false, ws: 3 }, { mon: null }, Hypr);
    assert.deepEqual(requests, ['workspace id:3']);
});

test('alternate bar wheel targets a slot in its own group and stops at the group edges', () => {
    const { Hypr, requests } = fixture('windows', xp, 11);
    wheelChip({ angleDelta: { y: -120 } }, { mon: lg, activeId: 1, base: 0, count: 5 }, Hypr);
    wheelChip({ angleDelta: { y: -120 } }, { mon: lg, activeId: 5, base: 0, count: 5 }, Hypr);
    wheelChip({ angleDelta: { y: -120 } }, { mon: null, activeId: 1, base: 0, count: 5 }, Hypr);
    assert.deepEqual(requests, ['workspace id:2']);
});

test('ordinary keyboard and Linux bar keep the existing numeric protocols', () => {
    const windows = fixture('windows', xp, 11);
    windows.Hypr.focusWorkspace(2);
    assert.deepEqual(windows.requests, ['workspace 2']);
    const linux = fixture('linux', lg, 1, true);
    click(linux.Hypr, lg, 2);
    assert.deepEqual(linux.requests, ['hl.dsp.focus({ workspace = "2" })']);
});
