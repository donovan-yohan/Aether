pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Services.SystemTray
import Caelestia.Config
import qs.components
import qs.services

StyledRect {
    id: root

    readonly property alias layout: layout
    readonly property alias items: items
    readonly property alias expandIcon: expandIcon

    readonly property int padding: Config.bar.tray.background ? Tokens.padding.medium : Tokens.padding.extraSmall
    readonly property int spacing: Config.bar.tray.background ? Tokens.spacing.medium : Tokens.spacing.extraSmall

    required property string screenName
    property bool expanded
    property real maximumHeight: Infinity
    signal hintRequested(Item anchor, var content)

    readonly property bool showIcons: expanded || !Config.bar.tray.compact
    readonly property real footerPadding: Config.bar.tray.background ? Tokens.padding.extraSmall : 0
    readonly property real footerHeight: Config.bar.tray.compact ? expandIcon.implicitHeight + spacing + footerPadding : padding
    readonly property real nonAnimHeight: showIcons
        ? Math.min(maximumHeight, layout.implicitHeight + padding + footerHeight)
        : Math.max(Config.bar.tray.background ? width : 0, expandIcon.implicitHeight + padding + footerPadding)

    clip: true
    visible: height > 0

    implicitWidth: Tokens.sizes.bar.innerWidth
    implicitHeight: nonAnimHeight

    color: Qt.alpha(Colours.tPalette.m3surfaceContainer, (Config.bar.tray.background && items.count > 0) ? Colours.tPalette.m3surfaceContainer.a : 0)
    radius: Tokens.rounding.full

    Item {
        id: viewport

        readonly property real scrollLimit: root.maximumHeight < Infinity && root.showIcons
            ? Math.max(0, layout.implicitHeight - height)
            : 0
        property real scrollOffset: 0
        onScrollLimitChanged: scrollOffset = Math.min(scrollOffset, scrollLimit)

        width: parent.width
        y: root.padding
        height: Math.max(0, root.height - y - root.footerHeight)
        clip: root.maximumHeight < Infinity

        Column {
            id: layout
            anchors.horizontalCenter: parent.horizontalCenter
            y: -viewport.scrollOffset
            spacing: Tokens.spacing.small

            opacity: root.showIcons ? 1 : 0
            enabled: root.showIcons

            add: Transition {
                Anim {
                    properties: "scale"
                    from: 0
                    to: 1
                    easing: Tokens.anim.standardDecel
                }
            }
            move: Transition {
                Anim {
                    properties: "scale"
                    to: 1
                    easing: Tokens.anim.standardDecel
                }
                Anim {
                    properties: "x,y"
                }
            }

            Repeater {
                id: items

                model: ScriptModel {
                    values: SystemTray.items.values.filter(i => i.status !== Status.Passive && !GlobalConfig.bar.tray.hiddenIcons.includes(i.id))
                }

                TrayItem {
                    id: trayItem
                    menuOpen: contextMenu.visible
                    onModelDataChanged: contextMenu.dismissFor(trayItem)
                    onHintRequested: (anchor, content) => root.hintRequested(anchor, content)
                    onContextRequested: (anchor, item) => contextMenu.showFor(anchor, item, appName)
                }
            }

            Behavior on opacity {
                Anim {
                    type: Anim.DefaultEffects
                }
            }
        }
    }

    TrayContextMenu {
        id: contextMenu
        Tokens.screen: root.screenName

        onAppMenuRequested: (anchor, item) => {
            const window = root.QsWindow.window;
            if (!window || anchor.modelData !== item)
                return;
            const point = anchor.mapToItem(null, anchor.width, anchor.height / 2);
            // Windows supplies a callback, not a readable menu tree. Let its owner
            // display the real menu instead of treating a middle click as right click.
            item.display(window, Math.round(point.x), Math.round(point.y));
        }
    }

    Loader {
        id: expandIcon

        asynchronous: true

        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom

        active: Config.bar.tray.compact && items.count > 0

        sourceComponent: Item {
            implicitWidth: expandIconInner.implicitWidth
            implicitHeight: expandIconInner.implicitHeight - Tokens.padding.small

            MaterialIcon {
                id: expandIconInner

                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Config.bar.tray.background ? Tokens.padding.extraSmall : -Tokens.padding.small
                text: "expand_less"
                color: Colours.palette.m3onSurfaceVariant
                fontStyle: Tokens.font.icon.medium
                rotation: root.expanded ? 180 : 0

                Behavior on rotation {
                    Anim {}
                }

                Behavior on anchors.bottomMargin {
                    Anim {}
                }
            }
        }
    }

    MouseArea {
        anchors.fill: parent
        enabled: viewport.scrollLimit > 0
        acceptedButtons: Qt.NoButton
        onWheel: event => {
            // The tray owns the entire hit area while it overflows. Consume even
            // at either limit so the parent bar's brightness shortcut cannot run.
            event.accepted = true;
            const row = items.itemAt(0);
            const rowPitch = (row?.implicitHeight ?? 0) + layout.spacing;
            const delta = event.pixelDelta.y || event.angleDelta.y * rowPitch / 120;
            viewport.scrollOffset = Math.max(0, Math.min(viewport.scrollLimit, viewport.scrollOffset - delta));
        }
    }

    Behavior on implicitHeight {
        Anim {}
    }
}
