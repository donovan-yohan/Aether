pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import Caelestia.Config
import Caelestia.I18n
import qs.components
import qs.components.containers
import qs.components.controls
import qs.components.widgets
import qs.modules.nexus.common
import qs.services

Item {
    id: root

    required property PopoutState popouts

    implicitWidth: Tokens.sizes.bar.audioWidth
    implicitHeight: layout.implicitHeight + Tokens.padding.small * 2

    ColumnLayout {
        id: layout

        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.spacing.medium

        ColumnLayout {
            Layout.fillWidth: true
            spacing: Tokens.spacing.extraSmall / 2

            Repeater {
                id: outputs
                model: ScriptModel {
                    values: Audio.sink?.ready && Audio.sink.audio ? [Audio.sink] : []
                }

                ConnectedRect {
                    id: control
                    required property PwNode modelData
                    Layout.fillWidth: true
                    implicitHeight: master.implicitHeight + Tokens.padding.medium * 2
                    first: true

                    MixerChannel {
                        id: master
                        anchors.fill: parent
                        anchors.margins: Tokens.padding.medium
                        modelData: control.modelData
                        label: Tr.tr("Master volume")
                    }
                }
            }

            AudioDeviceButton {
                first: outputs.count === 0
                shortcut: true
                inputDevice: false
                onClicked: root.popouts.audioDeviceRequested(inputDevice)
            }

            AudioDeviceButton {
                last: true
                shortcut: true
                inputDevice: true
                onClicked: root.popouts.audioDeviceRequested(inputDevice)
            }
        }

        StyledText {
            Layout.fillWidth: true
            text: Tr.tr("App volumes")
            font: Tokens.font.body.builders.medium.weight(Font.Medium).build()
            elide: Text.ElideRight
        }

        StyledFlickable {
            id: list
            Layout.fillWidth: true
            implicitHeight: Math.min(contentHeight, 420, Screen.height * 0.5)
            contentHeight: apps.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.VerticalFlick
            ScrollBar.vertical: StyledScrollBar {
                flickable: list
                policy: ScrollBar.AlwaysOn
            }

            AppMixer {
                id: apps
                width: list.width - (list.contentHeight > list.height ? Tokens.padding.small : 0)
            }
        }

        IconTextButton {
            Layout.fillWidth: true
            Layout.topMargin: Tokens.spacing.small
            inactiveColour: Colours.palette.m3primaryContainer
            inactiveOnColour: Colours.palette.m3onPrimaryContainer
            verticalPadding: Tokens.padding.extraSmall
            text: Tr.tr("Open settings")
            icon: "settings"

            onClicked: root.popouts.detachRequested("audio")
        }
    }
}
