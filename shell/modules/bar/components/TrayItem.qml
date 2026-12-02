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
    property bool hintSuppressed: false
    readonly property bool isWindows: Qt.platform.os === "windows"
    readonly property string appName: modelData?.title?.trim() || modelData?.tooltipTitle?.trim() || modelData?.id || ""
    readonly property bool wantsHint: isWindows && enabled && visible && containsMouse && !pressed && !hintSuppressed && appName !== ""

    signal hintRequested(Item anchor, var content)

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
    onContainsMouseChanged: if (!containsMouse) hintSuppressed = false

    acceptedButtons: Qt.LeftButton | Qt.RightButton | (isWindows ? Qt.MiddleButton : Qt.NoButton)
    hoverEnabled: isWindows
    Accessible.name: appName
    implicitWidth: Tokens.font.body.small.pointSize * 2
    implicitHeight: Tokens.font.body.small.pointSize * 2

    onClicked: event => {
        if (event.button === Qt.LeftButton)
            modelData.activate();
        else if (isWindows && event.button === Qt.RightButton) {
            const window = root.Window.window;
            if (!window || !modelData.hasMenu)
                return;
            // The app owns the native popup. Don't show a hint over it while the pointer stays here.
            hintSuppressed = containsMouse;
            const point = root.mapToItem(null, root.width, root.height / 2);
            modelData.display(window, Math.round(point.x), Math.round(point.y));
        } else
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
