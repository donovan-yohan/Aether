pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import Quickshell.Windows as Win
import qs.utils
import "workspaceAppearancePolicy.js" as Policy

Singleton {
    id: root

    readonly property string configPath: `${Paths.config}/workspace-appearance.json`
    property var config: null
    // Defer native reads until opted in, then keep verifying ownership during opt-out.
    // No config is an inherit intent only while the physical + WM join is still valid.
    property bool _trackOwnership: false
    onConfigChanged: if (config) _trackOwnership = true
    // Bracket access keeps older engines/Wayland installations inert, with no compatibility fallback.
    readonly property var targets: _trackOwnership ? Win.Displays["appearanceTargets"] ?? [] : []
    readonly property var wm: _trackOwnership ? Hyprland["appearanceMonitors"] ?? [] : []
    readonly property var attachments: targets.length && typeof Hyprland["appearanceSource"] === "function"
        ? Quickshell.screens.map(screen => ({screen, source: Hyprland.appearanceSource(screen)})) : []
    readonly property bool reducedMotion: _trackOwnership && (config?.reduceMotion || !Win.InputSettings.clientAreaAnimations)

    function route(screen: ShellScreen): var {
        if (!_trackOwnership || !screen)
            return null;
        const source = attachments.find(row => row.screen === screen)?.source;
        const matched = Policy.assignment(source, attachments.map(row => row.source), targets, wm);
        return matched ? {identity: matched.identity, workspaceId: matched.workspaceId, profile: Policy.resolve(config, matched)} : null;
    }

    FileView {
        path: Qt.platform.os === "windows" ? root.configPath : ""
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        onLoadFailed: root.config = null
        onLoaded: {
            root.config = Policy.parse(text());
            if (!root.config)
                console.warn("Workspace appearance: no valid enabled profile in " + root.configPath);
        }
    }
}
