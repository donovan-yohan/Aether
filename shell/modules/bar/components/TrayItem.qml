pragma ComponentBehavior: Bound

import QtQuick
import Quickshell.Services.SystemTray
import Caelestia.Config
import qs.components.effects
import qs.services
import qs.utils

MouseArea {
    id: root

    required property SystemTrayItem modelData
    property bool menuOpen: false
    readonly property bool isWindows: Qt.platform.os === "windows"
    readonly property string appName: modelData?.title?.trim() || modelData?.tooltipTitle?.trim() || modelData?.id || ""
    readonly property bool wantsHint: isWindows && enabled && visible && containsMouse && !pressed && !menuOpen && appName !== ""

    signal hintRequested(Item anchor, var content)
    signal contextRequested(Item anchor, var item)

    function publishHint(): void {
        hintRequested(root, {
            title: appName,
            detail: modelData.tooltipTitle === appName ? "" : modelData.tooltipTitle
        });
    }

    onWantsHintChanged: {
        if (wantsHint) {
            hintDelay.restart();
        } else {
            hintDelay.stop();
            if (isWindows)
                hintRequested(root, null);
        }
    }
    onAppNameChanged: if (wantsHint && !hintDelay.running) publishHint()

    acceptedButtons: Qt.LeftButton | Qt.RightButton | (isWindows ? Qt.MiddleButton : Qt.NoButton)
    hoverEnabled: isWindows
    Accessible.name: appName
    implicitWidth: Tokens.font.body.small.pointSize * 2
    implicitHeight: Tokens.font.body.small.pointSize * 2

    onClicked: event => {
        if (event.button === Qt.LeftButton)
            modelData.activate();
        else if (isWindows && event.button === Qt.RightButton)
            contextRequested(root, modelData);
        else
            modelData.secondaryActivate();
    }

    Timer {
        id: hintDelay
        interval: 400
        onTriggered: if (root.wantsHint) root.publishHint()
    }

    ColouredIcon {
        id: icon

        anchors.fill: parent
        source: Icons.getTrayIcon(root.modelData.id, root.modelData.icon)
        colour: Colours.palette.m3secondary
        layer.enabled: Config.bar.tray.recolour
    }
}
