pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import Quickshell.Windows as Win
import Caelestia.I18n
import Caelestia.Services
import qs.components.misc

Singleton {
    id: root

    readonly property var toplevels: Hyprland.toplevels
    readonly property var workspaces: Hyprland.workspaces
    readonly property var monitors: Hyprland.monitors
    readonly property bool usingLua: Hyprland.usingLua

    readonly property HyprlandToplevel activeToplevel: {
        const t = Hyprland.activeToplevel;
        return t?.workspace?.name.startsWith("special:") || Hyprland.focusedWorkspace?.toplevels.values.length > 0 ? t : null;
    }
    readonly property HyprlandWorkspace focusedWorkspace: Hyprland.focusedWorkspace
    readonly property HyprlandMonitor focusedMonitor: Hyprland.focusedMonitor
    // a game or video covers the screen: what the Super keys open has to go on the Overlay layer to be seen
    readonly property bool fullscreenUp: Win.WindowManager.fullscreenApp || (focusedWorkspace?.toplevels.values.some(t => t.lastIpcObject.fullscreen > 1) ?? false)
    readonly property int activeWsId: focusedWorkspace?.id ?? 1

    readonly property HyprKeyboard keyboard: extras.devices.keyboards.find(kb => kb.main) ?? null
    readonly property bool capsLock: keyboard?.capsLock ?? false
    readonly property bool numLock: keyboard?.numLock ?? false
    readonly property string defaultKbLayout: keyboard?.layout.split(",")[0] ?? "??"
    readonly property string kbLayoutFull: keyboard?.activeKeymap ?? Tr.trCtx("Unknown", "keyboard layout")
    readonly property string kbLayout: kbMap.get(kbLayoutFull) ?? "??"
    readonly property var kbMap: new Map()

    readonly property alias extras: extras
    readonly property alias options: extras.options
    readonly property alias devices: extras.devices

    property string lastSpecialWorkspace: ""

    signal configReloaded

    function dispatch(request: string): void {
        Hyprland.dispatch(request);
    }

    function focusWorkspace(ws: var): void {
        dispatch(usingLua ? `hl.dsp.focus({ workspace = "${ws}" })` : `workspace ${ws}`);
    }

    function panelWorkspace(screen: ShellScreen): var {
        if (Qt.platform.os !== "windows" || !screen || typeof Hyprland["appearanceSource"] !== "function")
            return null;
        const rows = Hyprland["appearanceMonitors"] ?? [];
        const source = Hyprland.appearanceSource(screen).toLowerCase();
        if (!source)
            return null;
        // The native GDI source joins the panel to the verified WM monitor row.
        // Neither Qt monitor order nor compatibility workspace IDs identify it.
        const owners = rows.filter(row => `\\\\.\\${row.name.toLowerCase()}` === source);
        const panel = owners.length === 1 ? owners[0].aetherWorkspacePanel : null;
        if (typeof panel?.deviceId !== "string" || !/^[a-z0-9_&.-]+$/i.test(panel.deviceId) || /^unknown$/i.test(panel.deviceId)
            || !Number.isInteger(panel.base) || panel.base < 0
            || !Number.isInteger(panel.slot) || panel.slot < 1
            || !Number.isInteger(panel.capacity) || panel.slot > panel.capacity
            || panel.base + panel.slot !== owners[0].activeWorkspaceId)
            return null;
        const identity = panel.deviceId.toLowerCase();
        return rows.filter(row => typeof row.aetherWorkspacePanel?.deviceId === "string"
            && row.aetherWorkspacePanel.deviceId.toLowerCase() === identity).length === 1 ? panel : null;
    }

    function panelWorkspaceGroup(panel: var, shown: int): var {
        if (!panel)
            return null;
        const offset = Math.floor((panel.slot - 1) / shown) * shown;
        return {base: panel.base + offset, count: Math.min(shown, panel.capacity - offset)};
    }

    function focusPanelWorkspace(ws: int, screen: ShellScreen, panel: var, toggleActive: bool): void {
        if (ws < 1)
            return;
        if (Qt.platform.os !== "windows") {
            if (toggleActive)
                root.toggleSpecial("special");
            else
                root.focusWorkspace(ws);
            return;
        }

        if (!screen || typeof Hyprland["wmConnected"] !== "function")
            return;
        if (panel || Hyprland.wmConnected()) {
            const current = root.panelWorkspace(screen);
            if (!panel || !current || panel.deviceId !== current.deviceId || panel.base !== current.base)
                return;
            const slot = ws - current.base;
            if (slot >= 1 && slot <= current.capacity)
                root.dispatch(`workspace panel:${current.deviceId}:${slot}`);
        } else if (root.monitorFor(screen)) {
            if (toggleActive)
                root.toggleSpecial("special");
            else
                root.dispatch(`workspace desktop:${ws}`);
        }
    }

    function toggleSpecial(name: string): void {
        dispatch(usingLua ? `hl.dsp.workspace.toggle_special("${name}")` : `togglespecialworkspace ${name}`);
    }

    function cycleSpecialWorkspace(direction: string): void {
        const openSpecials = workspaces.values.filter(w => w.name.startsWith("special:") && w.lastIpcObject.windows > 0);

        if (openSpecials.length === 0)
            return;

        const activeSpecial = focusedMonitor.lastIpcObject.specialWorkspace.name ?? "";

        if (!activeSpecial) {
            if (lastSpecialWorkspace) {
                const workspace = workspaces.values.find(w => w.name === lastSpecialWorkspace);
                if (workspace && workspace.lastIpcObject.windows > 0) {
                    focusWorkspace(lastSpecialWorkspace);
                    return;
                }
            }
            focusWorkspace(openSpecials[0].name);
            return;
        }

        const currentIndex = openSpecials.findIndex(w => w.name === activeSpecial);
        let nextIndex = 0;

        if (currentIndex !== -1) {
            if (direction === "next")
                nextIndex = (currentIndex + 1) % openSpecials.length;
            else
                nextIndex = (currentIndex - 1 + openSpecials.length) % openSpecials.length;
        }

        focusWorkspace(openSpecials[nextIndex].name);
    }

    function monitorNames(): list<string> {
        return monitors.values.map(e => e.name);
    }

    function monitorFor(screen: ShellScreen): HyprlandMonitor {
        return Hyprland.monitorFor(screen);
    }

    function hasFullscreenOn(workspace: HyprlandWorkspace, monitor: HyprlandMonitor): bool {
        if (!monitor)
            return false;

        if (Qt.platform.os === "windows") {
            // The workspace of an unassigned HWND is only a focus fallback. Its visible surface
            // belongs to the physical display's normal workspace, not to the focused workspace.
            const normal = workspace === monitor.activeWorkspace;
            return root.toplevels.values.some(t => t.monitor === monitor && t.lastIpcObject.visibleFullscreen
                && (t.lastIpcObject.workspaceFallback ? normal : !!workspace && t.workspace === workspace));
        }

        return workspace?.toplevels.values.some(t => t.monitor === monitor && t.lastIpcObject.fullscreen > 1) ?? false;
    }

    function hasFullscreenOnSelectedWorkspace(monitor: HyprlandMonitor): bool {
        const specialName = monitor?.lastIpcObject.specialWorkspace?.name;
        if (specialName) {
            const special = root.workspaces.values.find(ws => ws.name === specialName);
            return !!special && root.hasFullscreenOn(special, monitor);
        }
        return root.hasFullscreenOn(monitor?.activeWorkspace ?? null, monitor);
    }

    function trimWsName(name: string): string {
        return name.startsWith("special:") ? name.slice("special:".length) : name;
    }

    function toplevelsForWs(ws: int, ignoredTags = []): list<HyprlandToplevel> {
        return toplevels.values.filter(t => t.workspace && t.workspace.id === ws && !isToplevelIgnored(t, ignoredTags));
    }

    function isToplevelIgnored(toplevel: HyprlandToplevel, ignoredTags = []): bool {
        const ipc = toplevel?.lastIpcObject;
        if (!ipc?.class || !ipc.mapped)
            return true;

        return ipc.tags?.some(tag => ignoredTags.includes(tag.replace(/\*$/, ""))) ?? false;
    }

    function reloadDynamicConfs(): void {
        if (usingLua) {
            extras.batchMessage(['eval hl.bind("Caps_Lock", hl.dsp.global("caelestia:refreshDevices"), { locked = true, non_consuming = true, ignore_mods = true, release = true })', 'eval hl.bind("Num_Lock", hl.dsp.global("caelestia:refreshDevices"), { locked = true, non_consuming = true, ignore_mods = true, release = true })', 'eval hl.bind("code:66", hl.dsp.global("caelestia:refreshDevices"), { locked = true, non_consuming = true, ignore_mods = true, release = true })']);
        } else {
            extras.batchMessage(["keyword bindlni ,Caps_Lock,global,caelestia:refreshDevices", "keyword bindlni ,Num_Lock,global,caelestia:refreshDevices", "keyword bindlni ,code:66,global,caelestia:refreshDevices"]);
        }
    }

    onUsingLuaChanged: reloadDynamicConfs()
    Component.onCompleted: reloadDynamicConfs()

    Connections {
        function onRawEvent(event: HyprlandEvent): void {
            const n = event.name;
            if (n.endsWith("v2"))
                return;

            if (n === "configreloaded") {
                root.configReloaded();
                root.reloadDynamicConfs();
            } else if (["workspace", "moveworkspace", "activespecial", "focusedmon"].includes(n)) {
                Hyprland.refreshWorkspaces();
                Hyprland.refreshMonitors();
            } else if (["openwindow", "closewindow", "movewindow"].includes(n)) {
                Hyprland.refreshToplevels();
                Hyprland.refreshWorkspaces();
            } else if (n.includes("mon")) {
                Hyprland.refreshMonitors();
            } else if (n.includes("workspace")) {
                Hyprland.refreshWorkspaces();
            } else if (n.includes("window") || n.includes("group") || ["pin", "fullscreen", "changefloatingmode", "minimize"].includes(n)) {
                Hyprland.refreshToplevels();
            }
        }

        target: Hyprland
    }

    Connections {
        function onLastIpcObjectChanged(): void {
            const specialName = root.focusedMonitor.lastIpcObject.specialWorkspace.name;

            if (specialName && specialName.startsWith("special:")) {
                root.lastSpecialWorkspace = specialName;
            }
        }

        target: root.focusedMonitor
    }

    FileView {
        id: kbLayoutFile

        path: Quickshell.env("CAELESTIA_XKB_RULES_PATH") || "" // Windows: no xkb rules file
        onLoaded: {
            const layoutMatch = text().match(/! layout\n([\s\S]*?)\n\n/);
            if (layoutMatch) {
                const lines = layoutMatch[1].split("\n");
                for (const line of lines) {
                    if (!line.trim() || line.trim().startsWith("!"))
                        continue;

                    const match = line.match(/^\s*([a-z]{2,})\s+([a-zA-Z() ]+)$/);
                    if (match)
                        root.kbMap.set(match[2], match[1]);
                }
            }

            const variantMatch = text().match(/! variant\n([\s\S]*?)\n\n/);
            if (variantMatch) {
                const lines = variantMatch[1].split("\n");
                for (const line of lines) {
                    if (!line.trim() || line.trim().startsWith("!"))
                        continue;

                    const match = line.match(/^\s*([a-zA-Z0-9_-]+)\s+([a-z]{2,}): (.+)$/);
                    if (match)
                        root.kbMap.set(match[3], match[2]);
                }
            }
        }
    }

    IpcHandler {
        function refreshDevices(): void {
            extras.refreshDevices();
        }

        function cycleSpecialWorkspace(direction: string): void {
            root.cycleSpecialWorkspace(direction);
        }

        function listSpecialWorkspaces(): string {
            return root.workspaces.values.filter(w => w.name.startsWith("special:") && w.lastIpcObject.windows > 0).map(w => w.name).join("\n");
        }

        target: "hypr"
    }

    // qmllint disable unresolved-type
    CustomShortcut {
        // qmllint enable unresolved-type
        name: "refreshDevices"
        description: "Reload devices"
        onPressed: extras.refreshDevices()
        onReleased: extras.refreshDevices()
    }

    HyprExtras {
        id: extras

        usingLua: Hyprland.usingLua
    }
}
