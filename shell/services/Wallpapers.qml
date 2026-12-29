pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Hyprland
import Quickshell.Windows as Win
import Caelestia.Config
import Caelestia.Models
import qs.services
import qs.utils
import "windowsBackgroundPolicy.js" as WindowsBackground

Searcher {
    id: root

    readonly property string currentNamePath: `${Paths.state}/wallpaper/path.txt`
    readonly property list<string> smartArg: GlobalConfig.services.smartScheme ? [] : ["--no-smart"]
    readonly property string fallback: Quickshell.shellPath("assets/wallpaper.webp")

    // Aether: the picture this PC's Windows desktop had, for the first start (a new install keeps the wallpaper the
    // person already chose). Empty when Windows shows a plain colour.
    function windowsPictures(): list<string> {
        const src = String(Win.Wallpaper.currentWallpaper() || "");
        if (!src)
            return [];
        // Windows' own converted copy: still there when the original was deleted, moved or is in a format we can't draw
        const copy = `${Quickshell.env("APPDATA")}/Microsoft/Windows/Themes/TranscodedWallpaper`;
        return [src, copy].filter(p => Win.FsUtils.classify(p) === "file");
    }

    property bool stoodIn: false

    // No usable saved wallpaper: a black desktop is never what someone means. Show the Windows picture (or the bundled
    // one) now. `save` = first start, so the CLI also keeps a copy of it and works out the colours; a saved wallpaper that
    // is only missing right now (a drive that mounts late) stays the saved one.
    function standIn(save: bool): void {
        if (root.stoodIn)
            return;
        root.stoodIn = true;
        const pics = root.windowsPictures();
        root.actualCurrent = pics.find(p => /(\.(jpe?g|png|webp|bmp)|TranscodedWallpaper)$/i.test(p)) ?? root.fallback;
        if (save) {
            // A first-run import shares the writer but never authorizes a Windows update.
            Qt.callLater(() => {
                if (root.wallpaperSaving || root.readCurrentWallpaper())
                    return;
                root.queuedWallpaperSave = { path: root.fallback, desktop: false,
                    args: [...pics.map(p => `--prefer=${p}`), ...root.smartArg] };
                root.runWallpaperSave();
            });
        }
    }

    function ensureWalls(dir: string): string {
        const def = `${Paths.pictures}/Wallpapers`;
        if (dir && dir.toLowerCase() === def.toLowerCase() && Win.FsUtils.classify(dir) !== "dir")
            Win.FsUtils.makePath(dir);
        return dir;
    }

    // A video wallpaper: it has no picture to read colours from, so the colours you have stay as they are and
    // the file path is written straight into path.txt (the background plays it - modules/background/Wallpaper.qml).
    readonly property var videoExt: /\.(mp4|webm|mkv|mov|avi|m4v|wmv|flv)$/i
    function isVideo(p: string): bool {
        return root.videoExt.test(String(p || ""));
    }

    property bool showPreview: false
    readonly property string current: showPreview ? previewPath : actualCurrent
    property string previewPath
    property string actualCurrent
    property bool previewColourLock
    property bool pendingPreviewClear

    readonly property bool windowsSyncAvailable: typeof Win.Wallpaper.syncWindowsBackgrounds === "function"
    readonly property var windowsBackgroundDisplays: Win.Displays.displays.filter(d => d.active && !!d.monitorPath)
    property string committedWallpaper
    property var activeWallpaperSave: null
    property var queuedWallpaperSave: null
    readonly property bool wallpaperSaving: !!(activeWallpaperSave || queuedWallpaperSave)
    property var pendingWindowsDesktop: null
    property string pendingWindowsLock
    property var applyingWindowsBackgrounds: null
    readonly property bool windowsDesktopBusy: applyingWindowsBackgrounds?.desktop ?? false
    readonly property bool windowsLockBusy: !!pendingWindowsLock || (applyingWindowsBackgrounds?.lock ?? false)
    readonly property bool canSetWindowsLockScreen: windowsSyncAvailable && !wallpaperSaving && !windowsLockBusy
        && WindowsBackground.isStill(committedWallpaper)
    property string windowsDesktopStatus
    property string windowsLockStatus

    function syncWindowsNow(): void {
        if (!root.wallpaperSaving && !root.windowsDesktopBusy && WinSettings.syncWindowsDesktop)
            root.queueWindowsDesktop(root.readCurrentWallpaper());
    }

    function setWindowsLockScreen(): void {
        if (!root.windowsSyncAvailable || root.wallpaperSaving || root.windowsLockBusy)
            return;
        const path = root.readCurrentWallpaper();
        if (!WindowsBackground.isStill(path)) {
            root.windowsLockStatus = "Save a still wallpaper in Aether first.";
            return;
        }
        // Own the exact saved default at the click. Later wallpaper changes cannot retarget it.
        root.pendingWindowsLock = path;
        root.windowsLockStatus = "Saving Windows lock screen…";
        root.scheduleWindowsBackgrounds();
    }

    function queueWindowsDesktop(path: string): void {
        if (!path || !root.windowsSyncAvailable || !WinSettings.loaded || !WinSettings.syncWindowsDesktop)
            return;
        root.pendingWindowsDesktop = { path, displays: WinSettings.windowsDesktopStills };
        root.scheduleWindowsBackgrounds();
    }

    function scheduleWindowsBackgrounds(): void {
        if (!root.applyingWindowsBackgrounds && (root.pendingWindowsDesktop || root.pendingWindowsLock)
                && (!root.pendingWindowsLock || !windowsSyncTimer.running))
            windowsSyncTimer.restart();
    }

    Connections {
        target: WinSettings

        function onSyncWindowsDesktopChanged(): void {
            if (WinSettings.syncWindowsDesktop)
                return;
            if (root.activeWallpaperSave)
                root.activeWallpaperSave.desktop = false;
            if (root.queuedWallpaperSave)
                root.queuedWallpaperSave.desktop = false;
            root.pendingWindowsDesktop = null;
        }
    }

    Timer {
        id: windowsSyncTimer

        interval: 250
        onTriggered: {
            if (root.applyingWindowsBackgrounds)
                return;
            const pending = root.pendingWindowsDesktop;
            const desktop = pending && !root.wallpaperSaving && WinSettings.loaded && WinSettings.syncWindowsDesktop
                && pending.path === root.readCurrentWallpaper() ? pending.path : "";
            const lock = root.pendingWindowsLock;
            root.pendingWindowsDesktop = null;
            root.pendingWindowsLock = "";
            if (!desktop && !lock)
                return;
            if (Win.Wallpaper.syncWindowsBackgrounds(desktop, desktop ? pending.displays : {}, lock)) {
                root.applyingWindowsBackgrounds = { desktop: !!desktop, lock: !!lock };
                if (desktop)
                    root.windowsDesktopStatus = "Saving Windows desktop backgrounds…";
            } else {
                if (desktop)
                    root.windowsDesktopStatus = "Windows is busy. Try Sync now again.";
                if (lock)
                    root.windowsLockStatus = "Windows is busy. Try Set Windows lock screen again.";
            }
        }
    }

    Connections {
        target: root.windowsSyncAvailable ? Win.Wallpaper : null
        ignoreUnknownSignals: true

        function onWindowsBackgroundsApplied(desktopError: string, lockError: string): void {
            const applied = root.applyingWindowsBackgrounds;
            if (!applied)
                return;
            if (applied.desktop)
                root.windowsDesktopStatus = desktopError || "Windows desktop backgrounds saved.";
            if (applied.lock)
                root.windowsLockStatus = lockError || "Windows lock screen set.";
            root.applyingWindowsBackgrounds = null;
            root.scheduleWindowsBackgrounds();
        }
    }

    function getCategoryFor(w: FileSystemEntry): string {
        let category = w.parentDir.slice(Paths.wallsdir.length + 1);
        if (category.includes("/"))
            category = category.slice(0, category.indexOf("/"));
        return category;
    }

    function nextWallpaper(): void {
        const paths = root.list.map(w => String(w.path));
        if (!paths.length)
            return;
        const norm = x => String(x).split(String.fromCharCode(92)).join("/").toLowerCase(); // paths come with / or \
        const i = paths.map(norm).indexOf(norm(root.actualCurrent));
        root.setWallpaper(paths[(i + 1) % paths.length]);
    }

    function setRandom(): void {
        // Aether: picked here (instant) instead of the caelestia CLI - and chosen ahead (nextRandom), so its
        // colours are already worked out when the key is pressed
        const pick = root.pickRandom();
        root.nextRandom = "";
        if (pick)
            root.setWallpaper(pick);
    }

    function setWallpaper(path: string): void {
        root.requestWallpaperSave(path, true);
    }

    function mirrorWallpaper(path: string): void {
        // A state-only observation is not user intent and cannot preempt an owned save.
        if (!root.wallpaperSaving)
            root.requestWallpaperSave(path, false);
    }

    function requestWallpaperSave(path: string, syncDesktop: bool): void {
        if (!path)
            return;
        // Match the path the Windows Process launcher actually passes to the CLI.
        // Qt file URLs can reach this boundary with a leading slash before the drive.
        if (Qt.platform.os === "windows" && /^\/[a-z]:[/\\]/i.test(path))
            path = path.slice(1);
        // Only the desktop follows later wallpaper changes.
        root.pendingWindowsDesktop = null;
        const canSync = syncDesktop && WinSettings.loaded && root.windowsSyncAvailable;
        root.queuedWallpaperSave = {
            path,
            desktop: canSync && WinSettings.syncWindowsDesktop && !root.isVideo(path),
            args: [...root.smartArg]
        };
        // Aether: colours that change WITH the wallpaper transition. When this wallpaper's colours were worked out
        // ahead (schemeCache), they are written now - every shell that follows Caelestia's colours recolours while the
        // transition plays, instead of ~400 ms later when the CLI is done. The CLI still runs and writes the same.
        const ahead = Colours.scheme === "dynamic" ? root.schemeCache[root.norm(path)] : undefined;
        if (ahead)
            schemeWriter.setText(ahead);
        actualCurrent = path;
        root.runWallpaperSave();
    }

    function runWallpaperSave(): void {
        if (root.activeWallpaperSave || !root.queuedWallpaperSave)
            return;
        // Do not start another producer while this CLI can still write. Coalesce waiting picks.
        const next = root.queuedWallpaperSave;
        root.activeWallpaperSave = next;
        root.queuedWallpaperSave = null;
        if (root.isVideo(next.path)) {
            // Videos keep the current scheme. Complete the small path write before releasing the queue.
            pathWriter.path = root.currentNamePath;
            pathWriter.setText(next.path.replace(/\\/g, "/") + "\n");
            pathWriter.path = "";
            root.finishWallpaperSave("");
            return;
        }
        saveProc.command = ["caelestia", "wallpaper", "-f", next.path, "--commit-receipt", ...next.args];
        saveProc.running = true;
    }

    function finishWallpaperSave(receipt: string): void {
        const save = root.activeWallpaperSave;
        if (!save)
            return;
        root.activeWallpaperSave = null;
        if (root.queuedWallpaperSave) {
            Qt.callLater(root.runWallpaperSave);
            return;
        }
        const persisted = root.readCurrentWallpaper();
        root.committedWallpaper = persisted;
        root.actualCurrent = persisted || root.fallback;
        root.previewColourLock = false;
        wallpaperState.reload();  // The directory may not have existed when FileView first loaded.
        if (save.desktop) {
            if (receipt && receipt === persisted)
                root.queueWindowsDesktop(receipt);
            else
                root.windowsDesktopStatus = "This wallpaper save could not be confirmed. Windows desktop backgrounds were not updated.";
        }
    }

    function readCurrentWallpaper(): string {
        committedFile.path = root.currentNamePath;
        committedFile.reload();
        return committedFile.text().trim();
    }

    function refreshWallpaperState(): void {
        if (root.wallpaperSaving)
            return;
        const wall = root.readCurrentWallpaper();
        root.committedWallpaper = wall;
        if (wall && Win.FsUtils.classify(wall.replace(/^file:\/+/, "")) === "file")
            root.actualCurrent = wall;
        else if (!root.actualCurrent)
            root.standIn(!wall && Win.FsUtils.classify(root.currentNamePath) !== "file");
        root.previewColourLock = false;
    }

    Process {
        id: saveProc

        stdout: StdioCollector { id: saveOutput }
        stderr: SplitParser {}
        onExited: (exitCode, exitStatus) => {
            const save = root.activeWallpaperSave;
            const path = save && exitCode === 0 && exitStatus === 0
                ? WindowsBackground.commitReceipt(saveOutput.text, save.path) : "";
            root.finishWallpaperSave(path);
        }
        onRunningChanged: {
            // FailedToStart emits runningChanged, but not exited. Normal exit has already settled.
            if (!saveProc.running)
                root.finishWallpaperSave("");
        }
    }

    FileView {
        id: pathWriter

        preload: false
        blockWrites: true
        printErrors: false
    }

    // ---------------- Aether: colours worked out ahead (for Alt+W next / Alt+Shift+W random) ----------------
    property var schemeCache: ({})        // normalised wallpaper path -> the scheme.json text the CLI would write
    property string nextRandom: ""        // the next random pick, chosen early so its colours can be ready
    property var warmQueue: []
    property string schemeKey: ""         // your variant / mode / flavour choice: a change makes every cached scheme stale

    function norm(x: var): string {
        return String(x ?? "").split(String.fromCharCode(92)).join("/").toLowerCase();
    }

    function nextPath(ahead: int): string {   // the wallpaper `ahead` steps after the current one (Alt+W)
        const paths = root.list.map(w => String(w.path));
        if (!paths.length)
            return "";
        const i = paths.map(root.norm).indexOf(root.norm(root.actualCurrent));
        return paths[(i + Math.max(1, ahead)) % paths.length];
    }

    function pickRandom(): string {
        const cur = root.norm(root.actualCurrent);
        if (root.nextRandom && root.norm(root.nextRandom) !== cur && root.list.some(w => root.norm(w.path) === root.norm(root.nextRandom)))
            return root.nextRandom;
        const paths = root.list.map(w => String(w.path)).filter(p => root.norm(p) !== cur);
        return paths.length ? paths[Math.floor(Math.random() * paths.length)] : "";
    }

    // work out the colours of what the keys will show next (one CLI preview each, ~250 ms, one at a time)
    function warm(): void {
        if (Colours.scheme !== "dynamic")
            return;
        if (!root.nextRandom || root.norm(root.nextRandom) === root.norm(root.actualCurrent))
            root.nextRandom = root.pickRandom();
        root.warmQueue = [root.nextPath(1), root.nextRandom, root.nextPath(2), root.nextPath(3)]
            .filter((p, i, a) => p && a.indexOf(p) === i && !root.isVideo(p) && !(root.norm(p) in root.schemeCache));
        root.runWarm();
    }

    function runWarm(): void {
        if (warmProc.running || !root.warmQueue.length)
            return;
        const p = root.warmQueue[0];
        root.warmQueue = root.warmQueue.slice(1);
        warmProc.path = p;
        warmProc.command = ["caelestia", "wallpaper", "-p", p, ...root.smartArg];
        warmProc.running = true;
    }

    onActualCurrentChanged: {
        warmTimer.restart();
        // a whole distro (Debian) draws its own wallpaper: the one you pick anywhere in Aether goes there too
        if (WinSettings.loaded && WinSettings.distroMode && actualCurrent !== "") {
            const p = String(actualCurrent).split(String.fromCharCode(92)).join("/");
            if (WinSettings.distroWallpaper !== p)
                WinSettings.distroWallpaper = p;
        }
    }
    onListChanged: warmTimer.restart()

    Timer {
        id: warmTimer

        interval: 700     // after the CLI of the wallpaper just set has started
        onTriggered: root.warm()
    }

    Process {
        id: warmProc

        property string path

        stdout: StdioCollector {
            onStreamFinished: {
                const t = text.trim();
                if (!t.startsWith("{"))
                    return;
                const c = Object.assign({}, root.schemeCache);
                c[root.norm(warmProc.path)] = t;
                root.schemeCache = c;
            }
        }
        onExited: Qt.callLater(root.runWarm)
    }

    // writes a worked-out scheme straight away (the CLI writes the same file a moment later)
    FileView {
        id: schemeWriter

        path: `${Paths.state}/scheme.json`
        printErrors: false
        watchChanges: true
        onFileChanged: reload()
        onLoaded: {
            try {
                const s = JSON.parse(text());
                // smart colours pick variant + mode per wallpaper (part of each cached result) - only your own choice counts
                const key = GlobalConfig.services.smartScheme ? `smart|${s.flavour}` : `${s.variant}|${s.mode}|${s.flavour}`;
                if (root.schemeKey && key !== root.schemeKey) {
                    root.schemeCache = {};   // variant / mode changed: work everything out again
                    warmTimer.restart();
                }
                root.schemeKey = key;
            } catch (e) {}
        }
    }

    function preview(path: string): void {
        previewPath = path;
        showPreview = true;

        if (Colours.scheme === "dynamic")
            getPreviewColoursProc.running = true;
    }

    function stopPreview(): void {
        showPreview = false;
        if (previewColourLock)
            pendingPreviewClear = true;
        else
            Colours.showPreview = false;
    }

    onPreviewColourLockChanged: {
        if (!previewColourLock && pendingPreviewClear)
            Colours.showPreview = false;
    }

    list: wallpapers.entries
    key: "relativePath"
    useFuzzy: GlobalConfig.launcher.useFuzzy.wallpapers
    extraOpts: useFuzzy ? ({}) : ({
            forward: false
        })

    IpcHandler {
        function get(): string {
            return root.actualCurrent;
        }

        function set(path: string): void {
            root.setWallpaper(path);
        }

        function list(): string {
            return root.list.map(w => w.path).join("\n");
        }

        // Aether: for a key (hyprland.conf exec): a random wallpaper, or the next one in the folder
        function random(): void {
            root.setRandom();
        }

        function next(): void {
            root.nextWallpaper();
        }

        function syncWindows(): void {
            root.syncWindowsNow();
        }

        function windowsDisplays(): string {
            return JSON.stringify(root.windowsBackgroundDisplays.map(d => ({ name: d.name, id: d.monitorPath, primary: d.primary })));
        }

        target: "wallpaper"
    }

    // Aether: the window manager's "aether, wallpaper next|random" binds arrive as an event - instant, no process
    // started per key press, so holding / hammering the key flows from one wallpaper into the next
    Connections {
        target: Hyprland

        function onRawEvent(event: var): void {
            if (event.name !== "aether")
                return;
            const what = String(event.data).trim();
            if (what === "wallpaper next")
                root.nextWallpaper();
            else if (what === "wallpaper random")
                root.setRandom();
        }
    }

    FileView {
        id: wallpaperState

        path: root.currentNamePath
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        onLoaded: {
            root.refreshWallpaperState();
        }
        onLoadFailed: {
            root.refreshWallpaperState();
        }
    }

    // Read the local commit record independently of the presentation watcher's async snapshots.
    FileView {
        id: committedFile

        preload: false
        blockAllReads: true
        printErrors: false
    }

    FileSystemModel {
        id: wallpapers

        recursive: true
        // Windows: a fresh install points at ~/Pictures/Wallpapers, which usually does not exist yet - make it
        // (only that default; a folder the user typed is never created behind their back)
        path: root.ensureWalls(Paths.wallsdir)
        filter: FileSystemModel.Images | FileSystemModel.Videos
    }

    // Aether: while Wallpaper Engine shows, the colours follow WE's wallpaper (its preview image) when the scheme is
    // "dynamic" - Aether's own wallpaper is hidden, so its colours would not match what is on screen
    function weScheme(): void {
        if (!WinSettings.weShown || !WinSettings.wePreview || Colours.scheme !== "dynamic")
            return;
        weSchemeProc.running = false;
        weSchemeProc.command = ["caelestia", "wallpaper", "-p", WinSettings.wePreview, ...root.smartArg];
        weSchemeProc.running = true;
    }

    Connections {
        target: WinSettings

        function onWeShownChanged(): void {
            weSchemeTimer.restart();
        }
        function onWePreviewChanged(): void {
            weSchemeTimer.restart();
        }
    }

    Connections {
        target: Colours

        function onSchemeChanged(): void {
            weSchemeTimer.restart();
        }
    }

    Timer {
        id: weSchemeTimer

        interval: 1500
        running: true   // once at start, in case WE already shows
        onTriggered: root.weScheme()
    }

    Process {
        id: weSchemeProc

        stdout: StdioCollector {
            onStreamFinished: {
                const t = text.trim();
                if (t.startsWith("{") && WinSettings.weShown)
                    schemeWriter.setText(t);
            }
        }
    }

    Process {
        id: getPreviewColoursProc

        command: ["caelestia", "wallpaper", "-p", root.previewPath, ...root.smartArg]
        stdout: StdioCollector {
            onStreamFinished: {
                Colours.load(text, true);
                Colours.showPreview = true;
            }
        }
    }
}
