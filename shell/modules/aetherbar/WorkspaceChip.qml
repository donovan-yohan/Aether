// Aether shell (AGPL-3.0-or-later). The existing numbered-workspace widget.
pragma ComponentBehavior: Bound

import QtQuick
import qs.services

Chip {
    id: wsChip
    property var screen: null
    required property string numberFontFamily
    hoverable: false
    pad: 6
    readonly property var occ: {
        const o = {};
        const l = Hypr.workspaces.values;
        for (let i = 0; i < l.length; i++)
            if (l[i].id > 0 && l[i].toplevels.values.length > 0)
                o[l[i].id] = true;
        return o;
    }
    readonly property var mon: wsChip.screen ? Hypr.monitorFor(wsChip.screen) : null
    readonly property int count: Math.max(1, AetherBarConfig.workspaces)
    readonly property var panelRoute: Hypr.panelWorkspace(wsChip.screen)
    readonly property var panelGroup: Hypr.panelWorkspaceGroup(panelRoute, count)
    readonly property int activeId: panelRoute ? panelRoute.base + panelRoute.slot : mon?.activeWorkspace?.id ?? Hypr.activeWsId
    readonly property int base: panelGroup?.base ?? Math.floor(Math.max(0, activeId - 1) / count) * count
    readonly property int visibleCount: panelGroup?.count ?? count
    readonly property real dot: wsChip.barH - 18
    readonly property var appearance: {
        const owner = ShellState.componentsFor(wsChip.screen)?.appearance;
        const workspaceId = owner?.route?.workspaceId;
        // The verified appearance reply can lead the accepted workspace model. Never
        // use global focus or the bar's configurable group size to establish agreement.
        return workspaceId > 0 && workspaceId === mon?.["wmActiveWorkspaceId"] && workspaceId === activeId
            && owner.accentMatchesRoute ? owner : null;
    }
    readonly property color activeFill: appearance?.accentFor(AetherStyle.primary) ?? AetherStyle.primary
    readonly property color activeInk: appearance?.hasAccent
        ? appearance.inkFor(activeFill) : AetherStyle.palette.m3onPrimary
    onWheel: e => {
        const next = wsChip.activeId + (e.angleDelta.y < 0 ? 1 : -1);
        if (next > wsChip.base && next <= wsChip.base + wsChip.visibleCount)
            Hypr.focusPanelWorkspace(next, wsChip.screen, wsChip.panelRoute, false);
    }
    Item {
        width: wsRow.width
        height: wsRow.height
        Rectangle {   // the active pill
            readonly property int idx: wsChip.activeId - wsChip.base - 1
            readonly property real len: wsChip.dot * (AetherBarConfig.wsNumbers ? 1 : 1.9) + 4
            x: wsChip.vertical ? -2 : idx * (wsChip.dot + 4) - 2
            y: wsChip.vertical ? idx * (wsChip.dot + 4) - 2 : -2
            width: wsChip.vertical ? wsChip.dot + 4 : len
            height: wsChip.vertical ? len : wsChip.dot + 4
            radius: Math.min(width, height) / 2
            color: wsChip.activeFill
            Behavior on x { NumberAnimation { duration: 380; easing.type: Easing.OutBack; easing.overshoot: 1.3 } }
            Behavior on y { NumberAnimation { duration: 380; easing.type: Easing.OutBack; easing.overshoot: 1.3 } }
        }
        Grid {
            id: wsRow
            rows: wsChip.vertical ? -1 : 1
            columns: wsChip.vertical ? 1 : -1
            spacing: 4
            Repeater {
                model: wsChip.visibleCount
                Item {
                    id: cell
                    required property int index
                    readonly property int ws: wsChip.base + index + 1
                    readonly property bool on: wsChip.activeId === ws
                    readonly property bool used: !!wsChip.occ[ws]
                    readonly property real len: on && !AetherBarConfig.wsNumbers ? wsChip.dot * 1.9 : wsChip.dot
                    width: wsChip.vertical ? wsChip.dot : len
                    height: wsChip.vertical ? len : wsChip.dot
                    Behavior on height { NumberAnimation { duration: 320; easing.type: Easing.OutCubic } }
                    Behavior on width { NumberAnimation { duration: 320; easing.type: Easing.OutCubic } }
                    Rectangle {
                        visible: !AetherBarConfig.wsNumbers
                        anchors.centerIn: parent
                        width: cell.on ? 0 : (cell.used ? 8 : 6)
                        height: width
                        radius: width / 2
                        color: cell.used ? AetherStyle.textMain : AetherStyle.outlineVar
                        Behavior on width { NumberAnimation { duration: 220 } }
                    }
                    Text {
                        visible: AetherBarConfig.wsNumbers
                        anchors.centerIn: parent
                        text: wsChip.panelRoute ? cell.ws - wsChip.panelRoute.base : cell.ws
                        font.family: wsChip.numberFontFamily
                        font.pixelSize: 12
                        font.weight: cell.on ? Font.Bold : Font.Medium
                        color: cell.on ? wsChip.activeInk : (cell.used ? AetherStyle.textMain : AetherStyle.textSub)
                    }
                    MouseArea {
                        anchors.fill: parent
                        anchors.margins: -2
                        cursorShape: Qt.PointingHandCursor
                        onClicked: if (!cell.on || wsChip.panelRoute) Hypr.focusPanelWorkspace(cell.ws, wsChip.screen, wsChip.panelRoute, false)
                    }
                }
            }
        }
    }
}
