pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import Caelestia.Config
import qs.components
import qs.services

Menu {
    id: root

    property Item anchorItem
    property QtObject trayItem
    property string appName
    signal appMenuRequested(Item anchor, var item)

    function showFor(anchor: Item, item: var, name: string): void {
        if (!anchor || !item)
            return;
        if (visible)
            close();
        anchorItem = anchor;
        trayItem = item;
        appName = name;
        popup(anchor, anchor.width + Tokens.spacing.small, 0);
    }

    function dismissFor(anchor: Item): void {
        if (anchorItem === anchor)
            close();
    }

    onAnchorItemChanged: {
        if (!anchorItem && visible)
            close();
    }
    onTrayItemChanged: {
        if (!trayItem && visible)
            close();
    }
    onClosed: Qt.callLater(root.clearSelection)

    function clearSelection(): void {
        // MenuItem can dismiss its menu as part of the same trigger dispatch.
        if (!visible) {
            anchorItem = null;
            trayItem = null;
            appName = "";
        }
    }

    title: appName
    popupType: Popup.Window
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    padding: Tokens.padding.small
    implicitWidth: Tokens.sizes.bar.trayMenuWidth + leftPadding + rightPadding
    enter: null
    exit: null

    background: Rectangle {
        radius: Tokens.rounding.large
        color: Colours.palette.m3surfaceContainer
        border.color: Colours.palette.m3outlineVariant
        border.width: 1
    }

    component ActionRow: MenuItem {
        id: row
        property string symbol
        hoverEnabled: true
        padding: Tokens.padding.small
        spacing: Tokens.spacing.medium
        implicitHeight: Math.max(30, contentItem.implicitHeight + topPadding + bottomPadding)
        Accessible.name: text

        background: Rectangle {
            radius: Tokens.rounding.medium
            color: row.highlighted ? Colours.palette.m3secondaryContainer : "transparent"
        }

        contentItem: Row {
            spacing: row.spacing
            MaterialIcon {
                anchors.verticalCenter: parent.verticalCenter
                text: row.symbol
                color: row.highlighted ? Colours.palette.m3onSecondaryContainer : Colours.palette.m3onSurfaceVariant
            }
            StyledText {
                anchors.verticalCenter: parent.verticalCenter
                text: row.text
                color: row.highlighted ? Colours.palette.m3onSecondaryContainer : Colours.palette.m3onSurface
            }
        }
    }

    MenuItem {
        enabled: false
        text: root.appName
        padding: Tokens.padding.small
        implicitHeight: contentItem.implicitHeight + topPadding + bottomPadding
        background: Item {}
        contentItem: StyledText {
            text: root.appName
            textFormat: Text.PlainText
            elide: Text.ElideRight
            color: Colours.palette.m3onSurfaceVariant
        }
    }

    ActionRow {
        symbol: "menu_open"
        text: qsTr("Open app menu")
        enabled: root.trayItem?.hasMenu ?? false
        onTriggered: {
            const anchor = root.anchorItem;
            const item = root.trayItem;
            root.close();
            // Release the Qt popup's grab before the app takes foreground.
            Qt.callLater(() => {
                if (anchor && item?.hasMenu)
                    root.appMenuRequested(anchor, item);
            });
        }
    }

    ActionRow {
        symbol: "open_in_new"
        text: qsTr("Open app")
        enabled: !!root.trayItem
        onTriggered: {
            const item = root.trayItem;
            root.close();
            item?.activate();
        }
    }
}
