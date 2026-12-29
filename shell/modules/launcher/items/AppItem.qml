import QtQuick
import Quickshell
import Quickshell.Widgets
import Caelestia.Config
import qs.components
import qs.services
import qs.utils
import "../../aethersettings"

Item {
    id: root

    required property DesktopEntry modelData
    required property var activateApp

    implicitHeight: Tokens.sizes.launcher.itemHeight * (Prefs.menuCompact ? 0.8 : 1)

    anchors.left: parent?.left
    anchors.right: parent?.right

    StateLayer {
        radius: Tokens.rounding.large
        onClicked: root.activateApp(root.modelData)
    }

    Item {
        anchors.fill: parent
        anchors.leftMargin: Tokens.padding.medium
        anchors.rightMargin: Tokens.padding.medium
        anchors.margins: Tokens.padding.small

        IconImage {
            id: icon

            visible: Prefs.menuIcons
            asynchronous: true
            source: Quickshell.iconPath(root.modelData?.icon, "image-missing")
            implicitSize: parent.height * 0.8

            anchors.verticalCenter: parent.verticalCenter
        }

        Item {
            anchors.left: icon.visible ? icon.right : parent.left
            anchors.leftMargin: Tokens.spacing.medium
            anchors.verticalCenter: parent.verticalCenter

            implicitWidth: parent.width - (icon.visible ? icon.width : 0) - favouriteIcon.width
            implicitHeight: name.implicitHeight + (comment.visible ? comment.implicitHeight : 0)

            StyledText {
                id: name

                text: root.modelData?.name ?? ""
                font: Tokens.font.body.medium
            }

            StyledText {
                id: comment

                text: root.modelData && !root.modelData.runInTerminal && GlobalConfig.launcher.temporaryWorkspaceApps.includes(root.modelData.id) ? "Run in temporary workspace" : (root.modelData?.comment || root.modelData?.genericName || root.modelData?.name) ?? ""
                visible: !Prefs.menuCompact
                font: Tokens.font.body.small
                color: Colours.palette.m3outline

                elide: Text.ElideRight
                width: root.width - icon.width - favouriteIcon.width - Tokens.rounding.extraLargeIncreased

                anchors.top: name.bottom
            }
        }

        Loader {
            id: favouriteIcon

            asynchronous: true
            anchors.verticalCenter: parent.verticalCenter
            anchors.right: parent.right
            active: root.modelData && Strings.testRegexList(GlobalConfig.launcher.favouriteApps, root.modelData.id)

            sourceComponent: MaterialIcon {
                text: "favorite"
                fill: 1
                color: Colours.palette.m3primary
            }
        }
    }
}
