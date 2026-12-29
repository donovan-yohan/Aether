pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import Caelestia.Config
import Caelestia.I18n
import qs.components
import qs.services

ColumnLayout {
    id: root

    readonly property var streams: Audio.streams.filter(n => n?.isSink && n.ready && n.audio)
        .sort((a, b) => appName(a).localeCompare(appName(b)) || a.id - b.id)

    function appName(node: PwNode): string {
        const app = node?.name;
        if (app === "qsw")
            return "Aether";
        const name = (app && DesktopEntries.heuristicLookup(app)?.name) || Audio.getStreamName(node);
        return app === "msrdc" && name === app ? Tr.tr("Remote Desktop") : name;
    }

    function channelName(node: PwNode): string {
        const name = appName(node);
        const channels = streams.filter(n => n?.name === node?.name);
        return channels.length > 1 ? `${name} · ${channels.indexOf(node) + 1}` : name;
    }

    function iconFor(node: PwNode): string {
        if (!node?.name || node.name === "qsw")
            return "";
        const icon = DesktopEntries.heuristicLookup(node.name)?.icon || node.properties["application.icon-name"] || node.name;
        const path = Quickshell.iconPath(icon, true) || (icon !== node.name ? Quickshell.iconPath(node.name, true) : "");
        // WSL's audio client runs without a window or a Start menu entry.
        if (!path && node.name === "msrdc" && Qt.platform.os === "windows")
            return Quickshell.iconPath(`${Quickshell.env("ProgramFiles")}/WSL/msrdc.exe`, true);
        return path;
    }

    spacing: Tokens.spacing.medium

    Repeater {
        model: ScriptModel { values: root.streams }

        MixerChannel {
            Layout.fillWidth: true
            label: root.channelName(modelData)
            appIcon: root.iconFor(modelData)

            Anim on scale {
                from: 0.7
                to: 1
            }
        }
    }

    StyledText {
        visible: root.streams.length === 0
        text: Tr.tr("No apps playing audio")
        color: Colours.palette.m3onSurfaceVariant
    }
}
