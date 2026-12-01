import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

// Execute the same plain JS used by the live QML (no reimplementation of admission).
const ctx = vm.createContext({});
const file = new URL('../../shell/services/windowsBackgroundPolicy.js', import.meta.url);
if (process.env.AETHER_BACKGROUND_BASELINE === '1') {
    // The predecessor observes persisted wallpaper but never dispatches a Windows sync.
    ctx.committedChange = () => false;
} else {
    vm.runInContext(readFileSync(file, 'utf8'), ctx);
}

test('a new persisted look queues a Windows sync only after initialization', () => {
    assert.equal(ctx.committedChange(false, '', 'C:/wall/boot.jpg'), false);
    assert.equal(ctx.committedChange(true, 'C:/wall/boot.jpg', 'C:/wall/day.jpg'), true);
    assert.equal(ctx.committedChange(true, 'C:/wall/day.jpg', 'c:\\wall\\DAY.jpg'), false);
    assert.equal(ctx.committedChange(true, 'C:/wall/day.jpg', ''), false);
});

if (process.env.AETHER_BACKGROUND_BASELINE !== '1') {
    test('disabling either target does not dispatch it; explicit lock still overrides a live source', () => {
        const plan = (desktop, lock, still) => JSON.parse(JSON.stringify(ctx.request('C:/wall/live.mp4', desktop, lock, { 'test-display': 'C:/wall/desk.png' }, still)));
        assert.equal(plan(false, false, ''), null);
        assert.deepEqual(plan(false, true, 'C:/wall/lock.png'), { desktop: '', displays: {}, lock: 'C:/wall/lock.png' });
        assert.deepEqual(plan(true, false, 'C:/wall/lock.png'), { desktop: 'C:/wall/live.mp4', displays: { 'test-display': 'C:/wall/desk.png' }, lock: '' });
    });
}
