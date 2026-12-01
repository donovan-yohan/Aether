import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

// Execute the same plain JS used by the live QML (no reimplementation of admission).
const ctx = vm.createContext({});
const file = new URL('../../shell/services/windowsBackgroundPolicy.js', import.meta.url);
vm.runInContext(readFileSync(file, 'utf8'), ctx);

test('the lock action offers still image formats, not known moving formats', () => {
    for (const ext of ['jpg', 'JPEG', 'png', 'webp', 'tif', 'TIFF', 'bmp'])
        assert.equal(ctx.isStill(`C:/wall/art.${ext}`), true, ext);
    for (const ext of ['mp4', 'mkv', 'webm', 'mov', 'avi', 'gif', 'jpg.tmp'])
        assert.equal(ctx.isStill(`C:/wall/art.${ext}`), false, ext);
    assert.equal(ctx.isStill(''), false);
});
