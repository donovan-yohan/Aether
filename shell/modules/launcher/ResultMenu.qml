pragma ComponentBehavior: Bound

import QtQuick
import Caelestia.Config
import qs.components
import qs.components.effects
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
        anchorItem = item;
        anchorX = point?.x ?? item.width * 0.55;
        anchorY = point?.y ?? item.height / 2;
        rows = actions;
        opened = true;
        items.currentIndex = 0;
        items.positionViewAtBeginning();
        forceActiveFocus(Qt.PopupFocusReason);
    }

    function close(): void {
        if (!opened)
            return;
        opened = false;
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
        anchors.fill: parent
        radius: Tokens.rounding.large
        level: 2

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
                onCurrentIndexChanged: if (currentIndex >= 0) positionViewAtIndex(currentIndex, ListView.Contain)

                delegate: StyledRect {
                    id: row

                    required property int index
                    required property var modelData
                    readonly property bool selected: index === items.currentIndex

                    width: items.width
                    height: root.rowHeight
                    radius: Tokens.rounding.small
                    color: selected ? Colours.palette.m3tertiaryContainer : "transparent"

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
                    }

                    StyledText {
                        id: hint

                        anchors.right: parent.right
                        anchors.rightMargin: Tokens.padding.medium
                        anchors.verticalCenter: parent.verticalCenter
                        text: row.modelData.shortcut
                        font: Tokens.font.body.small
                        color: row.selected ? Colours.palette.m3onTertiaryContainer : Colours.palette.m3onSurfaceVariant
                    }

                    StyledText {
                        anchors.left: icon.right
                        anchors.leftMargin: Tokens.spacing.medium
                        anchors.right: hint.left
                        anchors.rightMargin: Tokens.spacing.small
                        anchors.verticalCenter: parent.verticalCenter
                        text: row.modelData.label
                        elide: Text.ElideRight
                        font: Tokens.font.body.medium
                        color: row.selected ? Colours.palette.m3onTertiaryContainer : Colours.palette.m3onSurface
                    }
                }
            }
        }
    }
}
