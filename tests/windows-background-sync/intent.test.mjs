import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

// Execute the QML callbacks with manually gated process/file/native boundaries.
const baseline = process.env.AETHER_BACKGROUND_BASELINE;
const repo = new URL('../../', import.meta.url);
const source = path => baseline
    ? execFileSync('git', ['show', `${baseline}:${path}`], { cwd: repo, encoding: 'utf8' })
    : readFileSync(new URL(path, repo), 'utf8');
const qml = source('shell/services/Wallpapers.qml');
const policy = source('shell/services/windowsBackgroundPolicy.js');
const bridge = source('shell/services/RyokuHost.qml');
const backgroundsSection = source('shell/modules/aethersettings/WindowsBackgroundsSection.qml');
const A = 'C:/wall/A.jpg', B = 'C:/wall/B.jpg', F = 'C:/wall/fallback.jpg';
const receipt = (path, selected = path) => `AETHER_WALLPAPER_COMMIT ${JSON.stringify({ path, selected })}\n`;

function fixture(initial = '', enabled = true, os = 'windows') {
    const root = {
        fallback: F, actualCurrent: '', committedWallpaper: '', wallpaperFileLoaded: false,
        lastSetAt: 0, windowsSyncAvailable: true, windowsSyncBusy: false, windowsSyncPending: false,
        pendingWindowsBackgrounds: null, activeWallpaperSave: null, queuedWallpaperSave: null,
        pendingWindowsDesktop: null, pendingWindowsLock: '', applyingWindowsBackgrounds: null,
        smartArg: [], schemeCache: {}, videoExt: /\.(mp4|webm)$/i,
    };
    const starts = [], applied = [], tasks = [];
    let disk = initial, tick = null, now = 50_000, viewText = initial;
    const proc = { command: [], receipt: '', stdout: { text: '' } };
    const ctx = vm.createContext({
        root, saveProc: proc, saveOutput: proc.stdout,
        WinSettings: { loaded: true, syncWindowsDesktop: enabled, syncWindowsLockScreen: false,
            windowsDesktopStills: {}, windowsLockStill: '' },
        Win: { FsUtils: { classify: p => p ? 'file' : 'missing' },
            Wallpaper: { currentWallpaper: () => '', syncWindowsBackgrounds: (...args) => (applied.push(args), true) } },
        Colours: { scheme: 'fixture' },
        Quickshell: { execDetached: args => starts.push(args) },
        Qt: { platform: { os }, callLater: fn => tasks.push(fn) },
        Date: { now: () => now },
        windowsSyncTimer: {
            get running() { return !!tick; },
            restart: () => { tick = () => ctx.applyPending(); },
        },
        pathWriter: { setText(text) { disk = text.trim(); } },
        committedFile: { reload() {}, text: () => disk },
        wallpaperState: { reload() {}, text: () => viewText },
        text: () => viewText,
        schemeWriter: { setText() { throw new Error('unexpected eager scheme write'); } },
    });
    Object.defineProperty(root, 'wallpaperSaving', { get: () => !!(root.activeWallpaperSave || root.queuedWallpaperSave) });
    let running = false;
    Object.defineProperty(proc, 'running', {
        get: () => running,
        set: value => { assert.equal(running, false, 'two concurrent save processes'); running = value; starts.push(proc.command); },
    });
    ctx.WindowsBackground = vm.runInNewContext(`${policy}\n({
        committedChange: typeof committedChange === 'function' ? committedChange : null,
        commitReceipt: typeof commitReceipt === 'function' ? commitReceipt : null,
        request: typeof request === 'function' ? request : null,
        isStill: typeof isStill === 'function' ? isStill : null,
    })`);
    for (const [, name, expression] of qml.matchAll(/^    readonly property bool (windowsDesktopBusy|windowsLockBusy|canSetWindowsLockScreen): ([^\n]+(?:\n        &&[^\n]+)?)/gm)) {
        Object.defineProperty(root, name, { get: () => vm.runInContext(`with (root) { (${expression}) }`, ctx) });
    }
    for (const match of qml.matchAll(/^    function (\w+)\(([^\n]*)\)(?:: [\w<>]+)? \{\n([\s\S]*?)^    \}/gm)) {
        const [, name, typedParams, body] = match;
        const params = typedParams.replace(/: \w+/g, '');
        root[name] = vm.runInContext(`(function (${params}) { with (root) { ${body} } })`, ctx);
    }
    function body(marker, param = '') {
        const start = qml.indexOf(marker);
        assert.notEqual(start, -1, marker);
        const from = start + marker.length;
        const code = qml.slice(from, qml.indexOf('\n        }', from));
        return vm.runInContext(`(function (${param}) { with (root) { ${code} } })`, ctx);
    }
    const watcher = qml.slice(qml.indexOf('path: root.currentNamePath\n        watchChanges: true'));
    assert.ok(watcher.length > 1, 'observe real wallpaper FileView');
    ctx.applyPending = body('id: windowsSyncTimer\n\n        interval: 250\n        onTriggered: {');
    const hasTrackedSave = qml.includes('id: saveProc');
    const exited = hasTrackedSave ? body('onExited: (exitCode, exitStatus) => {', 'exitCode, exitStatus') : null;
    const startupFailed = hasTrackedSave ? body('onRunningChanged: {') : null;
    const onApplied = body('function onWindowsBackgroundsApplied(desktopError: string, lockError: string): void {', 'desktopError, lockError');
    function watch(value, error = false) {
        viewText = value;
        const marker = error ? 'onLoadFailed: {' : 'onLoaded: {';
        const offset = watcher.indexOf(marker);
        assert.notEqual(offset, -1);
        const from = offset + marker.length;
        vm.runInContext(`(function () { with (root) { ${watcher.slice(from, watcher.indexOf('\n        }', from))} } })()`, ctx);
    }
    return {
        root, settings: ctx.WinSettings, starts, applied, proc, watch,
        storage(value) { disk = value; }, elapsed() { now += 100_000; },
        select(path) { root.setWallpaper(path); },
        explicit() { (root.syncWindowsNow ?? root.queueWindowsBackgrounds)(); },
        clickLock() {
            const button = backgroundsSection.match(/^    Btn \{\n        text: "Set Windows lock screen"\n([\s\S]*?)^    \}/m)?.[1];
            assert.ok(button, 'the explicit lock screen button exists');
            const [, enabled] = button.match(/enabled: (.+)/);
            const [, clicked] = button.match(/onClicked: (.+)/);
            const env = { Cae: { Wallpapers: root } };
            if (!vm.runInNewContext(enabled, env)) return false;
            vm.runInNewContext(clicked, env);
            return true;
        },
        optDesktop(value) {
            ctx.WinSettings.syncWindowsDesktop = value;
            if (hasTrackedSave) body('function onSyncWindowsDesktopChanged(): void {')();
        },
        nativeDone(desktopError = '', lockError = '') { onApplied(desktopError, lockError); },
        ryoku(path) {
            const code = bridge.match(/onRead: line => \{\n([\s\S]+?)^            \}/m)[1];
            const bridgeRoot = { synced: true, aetherWall: root.actualCurrent, norm: p => p.toLowerCase() };
            const handler = vm.runInNewContext(`line => { ${code} }`, { root: bridgeRoot, Wallpapers: root });
            handler(JSON.stringify({ default: { path, live: false } }));
        },
        drain() { while (tasks.length) tasks.shift()(); },
        timer() { const fn = tick; tick = null; fn?.(); },
        exit(code, output, status = 0) {
            if (!exited) return;
            assert.equal(running, true, 'a tracked save reached exit');
            proc.stdout.text = output;
            running = false;
            exited(code, status);
        },
        failStart() {
            if (!startupFailed) return;
            running = false;
            startupFailed();
        },
    };
}

test('empty-startup repair and later watcher changes are not Windows intent', () => {
    const f = fixture();
    f.watch('');
    f.storage(F); f.watch(F); f.timer();
    f.elapsed(); f.storage(A); f.watch(A); f.timer();
    assert.deepEqual(f.applied, []);
});

test('missing-state first selection publishes only after tracked success, without waiting for the watcher', () => {
    const f = fixture();
    f.watch('', true);
    f.select(A);
    f.storage(A); f.timer();
    assert.deepEqual(f.applied, [], 'disk alone is not an acknowledgement');
    f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.deepEqual(f.applied.map(([path]) => path), [A]);
    f.watch(A); f.timer();
    assert.equal(f.applied.length, 1);
});

test('a Windows URL-style selection matches the actual CLI argument and commit receipt', () => {
    const f = fixture(F);
    f.select(`/${A}`);
    f.storage(A);
    f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.deepEqual(f.applied.map(([path]) => path), [A]);
    assert.equal(f.starts[0][3], A);

    const linux = fixture(F, true, 'linux');
    linux.select(`/${A}`);
    assert.equal(linux.starts[0][3], `/${A}`, 'a Unix absolute path stays literal');
});

test('held older choice cannot launch in parallel or publish, even beyond the old 3 s window', () => {
    const f = fixture(F);
    f.watch(F); f.select(A); f.select(B); f.elapsed();
    assert.deepEqual(f.starts.map(args => args[3]), [A]);
    f.storage(A); f.watch(A); f.timer();
    assert.equal(f.root.actualCurrent, B);
    f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.deepEqual(f.starts.map(args => args[3]), [A, B]);
    assert.deepEqual(f.applied, []);
    f.storage(B); f.exit(0, receipt(B)); f.drain(); f.timer();
    assert.deepEqual(f.applied.map(([path]) => path), [B]);
});

test('failed, abnormal and no-receipt saves cannot use watcher state as acknowledgement', () => {
    for (const [code, output, status] of [[1, receipt(A), 0], [0, receipt(A), 1], [0, '', 0]]) {
        const f = fixture(F);
        f.watch(F); f.select(A); f.storage(A); f.watch(A);
        f.exit(code, output, status); f.drain(); f.timer();
        assert.deepEqual(f.applied, [], `code=${code}, status=${status}, receipt=${!!output}`);
        assert.equal(f.root.wallpaperSaving, false);
    }
});

test('failed start releases the lane; a later action can succeed', () => {
    const f = fixture(F);
    f.watch(F); f.select(A); f.failStart(); f.drain(); f.timer();
    assert.deepEqual(f.applied, []);
    assert.equal(f.root.wallpaperSaving, false);
    f.select(B); f.storage(B); f.exit(0, receipt(B)); f.drain(); f.timer();
    assert.deepEqual(f.applied.map(([path]) => path), [B]);
});

test('new intent or changed disk retires an already queued native publication', () => {
    for (const preempt of [f => f.select(B), f => f.storage(B)]) {
        const f = fixture(F);
        f.watch(F); f.select(A); f.storage(A); f.exit(0, receipt(A)); f.drain();
        preempt(f); f.timer();
        assert.deepEqual(f.applied, []);
    }
});

test('explicit Sync uses persisted state, not preview or a pending selection', () => {
    const f = fixture(F);
    f.watch(F); f.root.previewPath = B; f.root.showPreview = true;
    f.explicit(); f.timer();
    assert.deepEqual(f.applied.map(([path]) => path), [F]);
    f.nativeDone();
    f.select(A); f.explicit(); f.timer();
    assert.equal(f.applied.length, 1);
});

test('a committed save with desktop sync off does not publish', () => {
    const f = fixture(F, false);
    f.watch(F); f.select(A); f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.deepEqual(f.applied, []);
});

test('receipt must belong to the selected action, not simply match disk', () => {
    const f = fixture(F);
    f.watch(F); f.select(A); f.storage(B);
    f.exit(0, receipt(B)); f.drain(); f.timer();
    assert.deepEqual(f.applied, []);
});

test('enabling sync during an older save does not authorize that save retroactively', () => {
    const f = fixture(F, false);
    f.watch(F); f.select(A); f.optDesktop(true);
    f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.deepEqual(f.applied, []);
    f.explicit(); f.timer();
    assert.deepEqual(f.applied.map(([path]) => path), [A]);
});

test('a late missing-state watcher result cannot hide a successful first save', () => {
    const f = fixture();
    f.select(A); f.storage(A); f.exit(0, receipt(A)); f.drain();
    f.watch('', true);
    assert.equal(f.root.actualCurrent, A);
    f.timer();
    assert.deepEqual(f.applied.map(([path]) => path), [A]);
});

test('an acknowledged selection updates only the desktop, never the lock screen', () => {
    const f = fixture(F);
    const monitorStills = { 'monitor-id': 'C:/wall/monitor.jpg' };
    f.settings.windowsDesktopStills = monitorStills;
    // This draft setting used to authorize an automatic lock-screen write.
    f.settings.syncWindowsLockScreen = true;
    f.watch(F); f.select(A); f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.deepEqual(JSON.parse(JSON.stringify(f.applied)), [[A, monitorStills, '']]);
});

test('revoking a queued desktop update cannot cancel an explicit lock action', () => {
    const f = fixture(F);
    f.watch(F); f.explicit(); f.timer();
    assert.equal(f.applied.length, 1);
    assert.equal(f.clickLock(), true);
    f.select(A); f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.equal(f.applied.length, 1);
    f.optDesktop(false); f.optDesktop(true);
    f.nativeDone('Desktop refused.'); f.timer();
    f.nativeDone(); f.timer();
    assert.deepEqual(f.applied.map(([desktop, , lock]) => [desktop, lock]), [[F, ''], ['', F]]);
    assert.equal(f.root.windowsDesktopStatus, 'Desktop refused.');
    assert.equal(f.root.windowsLockStatus, 'Windows lock screen set.');
});

test('mirrored Ryogami state can reconcile the shell but cannot publish Windows backgrounds', () => {
    const f = fixture(F);
    f.watch(F); f.ryoku(A); f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.equal(f.root.actualCurrent, A);
    assert.deepEqual(f.applied, []);
    f.select(B); f.ryoku(F); f.storage(B); f.exit(0, receipt(B)); f.drain(); f.timer();
    assert.deepEqual(f.applied.map(([p]) => p), [B]);
});

test('one lock click takes the saved default, independent of preview, monitor stills and desktop opt-in', () => {
    const f = fixture(A, false);
    f.settings.windowsDesktopStills = { 'monitor-id': 'C:/wall/monitor.jpg' };
    f.watch(A); f.root.previewPath = 'C:/wall/preview.jpg'; f.root.showPreview = true;
    assert.equal(f.clickLock(), true);
    assert.equal(f.clickLock(), false, 'pending lock action disables the button');
    f.root.setWindowsLockScreen(); // a retained callback cannot duplicate a pending action
    f.timer();
    assert.equal(f.clickLock(), false, 'in-flight lock action disables the button');
    f.nativeDone(); f.timer();
    f.select(B); f.storage(B); f.exit(0, receipt(B)); f.drain(); f.timer();
    f.optDesktop(true);
    f.select(F); f.storage(F); f.exit(0, receipt(F)); f.drain(); f.timer(); f.nativeDone();
    f.ryoku(A); f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.deepEqual(JSON.parse(JSON.stringify(f.applied)), [
        ['', {}, A], [F, f.settings.windowsDesktopStills, ''],
    ]);
    assert.equal(f.root.windowsLockStatus, 'Windows lock screen set.');
});

test('no lock action uses a missing, blank or moving wallpaper instead of a saved still', () => {
    for (const path of ['', '   ', 'C:/wall/live.mp4', 'C:/wall/animation.GIF']) {
        const f = fixture(path, false);
        f.watch(path, path === ''); f.root.previewPath = A; f.root.showPreview = true;
        f.settings.windowsDesktopStills = { 'monitor-id': B };
        assert.equal(f.clickLock(), false, path);
        f.root.setWindowsLockScreen(); f.timer();
        assert.deepEqual(f.applied, [], path);
        assert.equal(f.root.windowsLockStatus, 'Save a still wallpaper in Aether first.');
    }
});

test('explicit desktop Sync now still forwards monitor stills for a shared video', () => {
    const video = 'C:/wall/live.mp4';
    const f = fixture(video);
    const monitorStills = { display1: A, display2: B };
    f.settings.windowsDesktopStills = monitorStills;
    f.watch(video);
    assert.equal(f.clickLock(), false);
    f.explicit(); f.timer();
    assert.deepEqual(JSON.parse(JSON.stringify(f.applied)), [[video, monitorStills, '']]);
});

test('desktop and lock requests can share the native lane with separate outcomes', () => {
    const f = fixture(F);
    const monitorStills = { 'monitor-id': 'C:/wall/monitor.jpg' };
    f.settings.windowsDesktopStills = monitorStills;
    f.watch(F); f.explicit(); f.timer();
    assert.equal(f.clickLock(), true);
    f.select(A); f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.equal(f.applied.length, 1, 'the first desktop request is still in flight');
    f.nativeDone(); f.timer();
    f.nativeDone('Desktop update refused.', ''); f.timer();
    assert.deepEqual(JSON.parse(JSON.stringify(f.applied)), [[F, monitorStills, ''], [A, monitorStills, F]]);
    assert.equal(f.root.windowsDesktopStatus, 'Desktop update refused.');
    assert.equal(f.root.windowsLockStatus, 'Windows lock screen set.');
});
test('a first-run import cannot overwrite or publish a newer choice', () => {
    const f = fixture();
    f.watch('', true); f.drain();
    assert.equal(f.starts[0][3], F);
    f.select(A); f.storage(F); f.exit(0, receipt(F)); f.drain(); f.timer();
    assert.deepEqual(f.applied, []);
    assert.equal(f.starts[1][3], A);
    f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.deepEqual(f.applied.map(([path]) => path), [A]);
});

test('video waits for the still writer and never authorizes a Windows update', () => {
    const f = fixture(F);
    const video = 'C:/wall/live.mp4';
    f.select(A); f.select(video);
    assert.equal(f.root.readCurrentWallpaper(), F);
    f.storage(A); f.exit(0, receipt(A)); f.drain(); f.timer();
    assert.equal(f.starts.length, 1);
    assert.equal(f.root.readCurrentWallpaper(), video);
    assert.equal(f.root.wallpaperSaving, false);
    assert.deepEqual(f.applied, []);
});
