pragma ComponentBehavior: Bound

import QtQuick
import Caelestia.Config
import qs.components
import qs.components.effects
import qs.modules.aethersettings as Theme
import qs.services

FocusScope {
    id: root

    required property real availableHeight
    required property real bottomEdge
    property Item anchorItem
    property real anchorX
    property real anchorY
    property var rows: []
    property bool opened: false

    signal dismissed()
    signal shortcutPressed(var event)

    readonly property int rowHeight: Math.max(36, Tokens.padding.medium * 2 + 18)
    readonly property int inset: Tokens.padding.extraSmall
    readonly property point origin: {
        const point = anchorItem?.mapToItem(root, anchorX, anchorY);
        return Qt.point(Math.max(8, Math.min(width - 8, point?.x ?? 8)),
                        Math.max(8, Math.min(height - 8, point?.y ?? 8)));
    }
    property real openingProgress: 0
    property real revealTime: 0

    objectName: "launcherResultMenu"
    visible: opened
    enabled: opened
    z: 25
    width: Math.max(0, Math.min(380, parent.width - Tokens.padding.large * 2))
    height: implicitHeight
    implicitHeight: Math.max(0, Math.min(availableHeight, rows.length * rowHeight + inset * 2))

    x: {
        const maximum = parent.width - width - Tokens.padding.large;
        const point = anchorItem?.mapToItem(parent, anchorX, anchorY);
        return Math.max(Tokens.padding.large, Math.min(maximum, point?.x ?? Tokens.padding.large));
    }
    y: {
        const maximum = bottomEdge - height - Tokens.padding.large;
        const point = anchorItem?.mapToItem(parent, anchorX, anchorY);
        return Math.max(Tokens.padding.large, Math.min(maximum, point?.y ?? Tokens.padding.large));
    }

    function openFor(item, actions, point): void {
        entrance.stop();
        openingProgress = 0;
        revealTime = 0;
        anchorItem = item;
        anchorX = point?.x ?? item.width * 0.55;
        anchorY = point?.y ?? item.height / 2;
        rows = actions;
        opened = true;
        items.currentIndex = 0;
        items.positionViewAtBeginning();
        forceActiveFocus(Qt.PopupFocusReason);
        entrance.start();
    }

    function close(): void {
        if (!opened)
            return;
        opened = false;
        entrance.stop();
        rows = [];
        anchorItem = null;
        dismissed();
    }

    function trigger(row): void {
        if (!row)
            return;
        close();
        row.invoke();
    }

    function duration(ms: int): int {
        return Math.round(ms / Theme.Prefs.motionSpeed);
    }

    ParallelAnimation {
        id: entrance

        // Match the Aether dashboard's opening spring; the menu starts smaller at its own anchor.
        NumberAnimation {
            target: root
            property: "openingProgress"
            from: 0
            to: 1
            duration: 460
            easing.type: Theme.Prefs.motion === "expressive" && Theme.Prefs.bounce > 0 ? Easing.OutBack : Easing.OutCubic
            easing.overshoot: 1.1
        }
        SequentialAnimation {
            PauseAnimation { duration: root.duration(92) }
            NumberAnimation { target: root; property: "revealTime"; to: 255; duration: root.duration(255) }
        }
    }

    Keys.onPressed: event => {
        switch (event.key) {
        case Qt.Key_Escape:
            close();
            break;
        case Qt.Key_Up:
            items.currentIndex = (items.currentIndex + items.count - 1) % items.count;
            break;
        case Qt.Key_Down:
            items.currentIndex = (items.currentIndex + 1) % items.count;
            break;
        case Qt.Key_Home:
            items.currentIndex = 0;
            break;
        case Qt.Key_End:
            items.currentIndex = items.count - 1;
            break;
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (event.isAutoRepeat) break;
            if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier | Qt.MetaModifier)) {
                shortcutPressed(event);
                return;
            }
            trigger(rows[items.currentIndex]);
            break;
        default:
            shortcutPressed(event);
            return;
        }
        event.accepted = true;
    }

    Elevation {
        id: panel

        readonly property real initialScale: 10 / Math.max(10, width, height)

        anchors.fill: parent
        radius: Tokens.rounding.large
        level: 2
        opacity: Math.max(0, Math.min(1, root.openingProgress * 1.6))
        scale: initialScale + (1 - initialScale) * root.openingProgress
        transformOrigin: Item.TopLeft
        transform: Translate {
            x: root.origin.x * (1 - panel.scale)
            y: root.origin.y * (1 - panel.scale)
        }

        StyledRect {
            anchors.fill: parent
            color: Colours.palette.m3surfaceContainerLow
            border.color: Colours.palette.m3outlineVariant
            border.width: 1
            radius: parent.radius

            ListView {
                id: items

                anchors.fill: parent
                anchors.margins: root.inset
                clip: true
                model: root.rows
                readonly property real stagger: Math.min(26, 110 / Math.max(1, count - 1))
                onCurrentIndexChanged: if (currentIndex >= 0) positionViewAtIndex(currentIndex, ListView.Contain)

                delegate: StyledRect {
                    id: row

                    required property int index
                    required property var modelData
                    readonly property bool selected: index === items.currentIndex
                    readonly property real elapsed: root.revealTime - index * items.stagger

                    function reveal(delay: real): real {
                        const t = Math.max(0, Math.min(1, (elapsed - delay) / 96));
                        return t * t * (3 - 2 * t);
                    }

                    width: items.width
                    height: root.rowHeight
                    radius: Tokens.rounding.small
                    color: selected ? Qt.alpha(Colours.palette.m3tertiaryContainer, reveal(0)) : "transparent"

                    Accessible.role: Accessible.MenuItem
                    Accessible.name: modelData.label
                    Accessible.onPressAction: root.trigger(modelData)

                    StateLayer {
                        color: row.selected ? Colours.palette.m3onTertiaryContainer : Colours.palette.m3onSurface
                        onClicked: root.trigger(row.modelData)
                    }

                    MaterialIcon {
                        id: icon

                        anchors.left: parent.left
                        anchors.leftMargin: Tokens.padding.medium
                        anchors.verticalCenter: parent.verticalCenter
                        text: row.modelData.icon
                        color: row.selected ? Colours.palette.m3onTertiaryContainer : Colours.palette.m3onSurfaceVariant
                        opacity: row.reveal(0)
                        transform: Translate { x: -8 * (1 - icon.opacity) }
                    }

                    StyledText {
                        id: hint

                        anchors.right: parent.right
                        anchors.rightMargin: Tokens.padding.medium
                        anchors.verticalCenter: parent.verticalCenter
                        text: row.modelData.shortcut
                        font: Tokens.font.body.small
                        color: row.selected ? Colours.palette.m3onTertiaryContainer : Colours.palette.m3onSurfaceVariant
                        opacity: row.reveal(36)
                        transform: Translate { x: -8 * (1 - hint.opacity) }
                    }

                    StyledText {
                        id: label

                        anchors.left: icon.right
                        anchors.leftMargin: Tokens.spacing.medium
                        anchors.right: hint.left
                        anchors.rightMargin: Tokens.spacing.small
                        anchors.verticalCenter: parent.verticalCenter
                        text: row.modelData.label
                        elide: Text.ElideRight
                        font: Tokens.font.body.medium
                        color: row.selected ? Colours.palette.m3onTertiaryContainer : Colours.palette.m3onSurface
                        opacity: row.reveal(18)
                        transform: Translate { x: -8 * (1 - label.opacity) }
                    }
                }
            }
        }
    }
}
