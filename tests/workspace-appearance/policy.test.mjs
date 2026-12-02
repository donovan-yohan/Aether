import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

const policy = vm.createContext({});
try {
    vm.runInContext(fs.readFileSync(new URL('../../shell/services/workspaceAppearancePolicy.js', import.meta.url), 'utf8').replace(/^\.pragma library\s*/, ''), policy);
} catch (error) {
    if (error.code !== 'ENOENT') throw error;
}
const west = 'DEL1234-5&1234&0&UID01', east = 'SAM4321-5&4321&0&UID02';
const gdi = n => `\\\\.\\DISPLAY${n}`;
const path = id => `\\\\?\\DISPLAY#${id.replace('-', '#')}#{guid}`;
const targets = [{ name: gdi(1), path: path(east) }, { name: gdi(7), path: path(west) }];
const row = (name, deviceId, slot, version = 1) => ({name, aetherAppearance: {version, deviceId, slot}});
const wm = [{...row('DISPLAY7', west, 4), activeWorkspaceId: 14}, {...row('DISPLAY1', east, 2), activeWorkspaceId: 2}];
const screens = [gdi(1), gdi(7)];

test('join physical targets and WM normal slot without geometry, index or focus', () => {
    const match = policy.assignment(gdi(7), screens, targets, wm);
    assert.equal(match?.identity, west.toLowerCase());
    assert.equal(match?.slot, 4);
    assert.equal(match?.workspaceId, 14);
    assert.equal(policy.assignment(gdi(1), screens, targets, wm)?.slot, 2);
    assert.equal(policy.assignment(gdi(1), screens, targets, wm)?.workspaceId, 2);
    for (const activeWorkspaceId of [undefined, null, '14', 0, -1, 14.5]) {
        const route = policy.assignment(gdi(7), screens, targets, [{...wm[0], activeWorkspaceId}, wm[1]]);
        assert.equal(route?.slot, 4, 'appearance still resolves when only the pill projection lacks its ID');
        assert.equal(route.workspaceId, null);
    }
});

test('refuse legacy WM, malformed, stale, mirrored and duplicate attach', () => {
    for (const rows of [[{name: 'DISPLAY7', activeWorkspace: {id: 14}}],
        [row('DISPLAY7', west, '4')], [row('DISPLAY7', west, 11)], [row('DISPLAY7', west, 4, 2)],
        [row('DISPLAY7', east, 4)], [row('DISPLAY1', west, 4)], [], [...wm, wm[0]],
        [...wm, row('DISPLAY2', west, 2)], [...wm, row('DISPLAY7', east, 2)]])
        assert.equal(policy.assignment(gdi(7), screens, targets, rows), null);
    assert.equal(policy.assignment(gdi(7), [gdi(1)], targets, wm), null);
    assert.equal(policy.assignment(gdi(7), [...screens, gdi(7)], targets, wm), null);
    assert.equal(policy.assignment(gdi(7), screens, [...targets, {name: gdi(7), path: ''}], wm), null);
    assert.equal(policy.assignment(gdi(7), screens, [...targets, {name: gdi(3), path: path(west)}], wm), null);
});

const config = {
    version: 1, enabled: true,
    profiles: {first: {image: 'C:\\Walls\\a#1.png', accent: '#AED9A1'}, second: {image: 'D:/Walls/b.jpg', accent: '#D2B6FA'}},
    defaults: {palette: 'first'},
    groups: {'1-3': {wallpaper: 'first'}, '4-5': {wallpaper: 'second'}},
    displays: {[west]: {defaults: {palette: 'second'}, groups: {'1-3': {palette: 'inherit'}, '4-5': {wallpaper: 'first'}}}}
};

test('resolve fields independently, stable slots/groups and defaults', () => {
    const cfg = policy.parse(JSON.stringify(config));
    const pick = (identity, slot) => policy.resolve(cfg, {identity: identity.toLowerCase(), slot});
    assert.equal(pick(east, 1).art, 'file:///C:/Walls/a%231.png');
    assert.equal(pick(east, 3).accent, '#aed9a1');
    assert.equal(pick(east, 4).art, 'file:///D:/Walls/b.jpg');
    assert.equal(policy.same(pick(east, 4), pick(east, 5)), true);
    assert.equal(pick(west, 2).accent, '');
    assert.equal(pick(west, 5).art, 'file:///C:/Walls/a%231.png');
    assert.equal(pick(west, 5).accent, '#d2b6fa');
    assert.equal(pick(west, 6).art, '');
    assert.equal(pick(west, 6).accent, '#d2b6fa');
    assert.equal(policy.resolve(cfg, null), null);
});

test('opt in only to supported local stills and exact non-overlapping rules', () => {
    for (const bad of ['{', '{}', JSON.stringify({...config, enabled: false}),
        JSON.stringify({...config, groups: {'2-4': {wallpaper: 'first'}}}),
        JSON.stringify({...config, defaults: {palette: 'typo'}}),
        ...['https://host/a.png', 'C:/a.mp4', '//host/a.png', 'C:/Walls/../a.png'].map(image =>
            JSON.stringify({...config, profiles: {...config.profiles, first: {image}}}))])
        assert.equal(policy.parse(bad), null);
});
