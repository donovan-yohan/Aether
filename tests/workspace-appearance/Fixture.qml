import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Windows as Win
import qs.components.controls
import qs.modules.aetherbar
import qs.modules.background
import qs.services

Item {
    id: root
    width: 640; height: 180
    property int peerNotices: 0
    property int leftNotices: 0
    property int westSlot: 1
    property int eastSlot: 1
    // Normally the publications move together; a test can hold the compatibility model.
    property int westModelOverride: -1
    property bool westUsingWm: true
    property bool connected: true
    property bool mirrored: false
    property bool attached: true
    property bool missing: false
    property bool quick: false
    property var heldPlate: null
    property var heldConfig: null
    function optOut() { heldConfig = WorkspaceProfiles.config; WorkspaceProfiles.config = null; }
    function optIn() { WorkspaceProfiles.config = heldConfig; }
    function holdWestPlate() { heldPlate = west._base.plate; }
    function selectSlots(west, east) { westSlot = west; eastSlot = east; }
    function focusSearch() { westSearch.forceActiveFocus(); }

    Component.onCompleted: {
        Quickshell.screens = Qt.binding(() => attached ? [westScreen, eastScreen] : [eastScreen]);
        Hyprland.appearanceMonitors = Qt.binding(() => connected ? [
            {name: 'DISPLAY1', activeWorkspaceId: eastSlot,
                aetherAppearance: {version: 1, deviceId: 'SAM4321-WIRE&2', slot: eastSlot}},
            {name: 'DISPLAY7', activeWorkspaceId: westSlot + 10,
                aetherAppearance: {version: 1, deviceId: 'DEL1234-WIRE&1', slot: westSlot}}] : []);
        Win.Displays.appearanceTargets = Qt.binding(() => [
            {name: westScreen.gdi, path: '\\\\?\\DISPLAY#DEL1234#WIRE&1#{guid}'},
            {name: eastScreen.gdi, path: '\\\\?\\DISPLAY#SAM4321#WIRE&2#{guid}'},
            ...(mirrored ? [{name: westScreen.gdi, path: ''}] : [])]);
        Win.InputSettings.clientAreaAnimations = Qt.binding(() => !quick);
    }

    function hostRoute(screen) {
        const selected = WorkspaceProfiles.route(screen);
        if (!selected?.profile?.art)
            return selected;
        const path = selected.profile.art.endsWith('b.png') ? (missing ? 'absent.png' : 'b.png') : 'a.png';
        return {identity: selected.identity, workspaceId: selected.workspaceId,
            profile: {art: Qt.resolvedUrl(path).toString(), accent: selected.profile.accent}};
    }

    function snapshot() {
        return JSON.stringify({
            activeId: westChip.activeId,
            west: String(westChip.activeFill), east: String(eastChip.activeFill),
            westInk: String(westChip.activeInk), search: String(westSearch.workspaceBadge),
            progress: west._progress, running: west._inFlight, pending: !!west._next,
            base: west._base.choice.art, identity: west._identity,
            owner: ShellState.componentsFor(westScreen)?.appearance === west,
            samePlate: !!heldPlate && west._base.plate === heldPlate,
            sourcePixels: [west._base.plate?.children[0]?.implicitWidth ?? 0,
                           west._base.plate?.children[0]?.implicitHeight ?? 0],
            leftNotices, peerNotices, searchFocused: westSearch.activeFocus, searchText: westSearch.text
        });
    }

    ShellScreen {
        id: westScreen
        activeId: root.westModelOverride < 0 ? root.westSlot + 10 : root.westModelOverride
        wmActiveWorkspaceId: root.westUsingWm ? activeId : 0
        name: 'Same model'; gdi: '\\\\.\\DISPLAY7'
    }
    ShellScreen { id: eastScreen; activeId: root.eastSlot; wmActiveWorkspaceId: activeId; name: 'Same model'; gdi: '\\\\.\\DISPLAY1' }
    Wallpaper {
        id: west
        width: 320; height: 180
        screen: westScreen
        route: root.hostRoute(screen)
        on_ProgressChanged: ++root.leftNotices
    }
    Wallpaper {
        x: 320; width: 320; height: 180
        screen: eastScreen
        route: root.hostRoute(screen)
    }
    WorkspaceChip {
        id: westChip
        x: 20; y: 10
        screen: westScreen; numberFontFamily: 'Arial'
    }
    WorkspaceChip {
        id: eastChip
        x: 340; y: 10
        screen: eastScreen; numberFontFamily: 'Arial'
        onActiveFillChanged: ++root.peerNotices
    }
    SearchBar {
        id: westSearch
        x: 20; y: 120
        width: 250; height: 44
        workspaceAppearance: ShellState.componentsFor(westScreen)?.appearance ?? null
    }
    SearchBar {
        x: 340; y: 120
        width: 250; height: 44
        workspaceAppearance: ShellState.componentsFor(eastScreen)?.appearance ?? null
    }
}
