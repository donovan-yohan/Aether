pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import Quickshell.Widgets
import Caelestia.Config
import Caelestia.I18n
import qs.components
import qs.components.controls
import qs.services
import qs.utils

RowLayout {
    id: root

    required property PwNode modelData
    required property string label
    property string appIcon
    readonly property bool master: !modelData?.isStream
    readonly property bool microphone: master && !!modelData && !modelData.isSink
    readonly property bool muted: !!modelData?.audio?.muted
    readonly property real level: modelData?.audio?.volume ?? 0

    spacing: Tokens.spacing.medium
    enabled: !!modelData?.ready && !!modelData.audio

    Loader {
        active: !root.master
        visible: active
        Layout.preferredWidth: Tokens.sizes.bar.innerWidth - Tokens.padding.medium
        Layout.preferredHeight: Layout.preferredWidth
        sourceComponent: root.modelData?.name === "qsw" ? shellLogo : applicationIcon

        Component {
            id: shellLogo
            Logo {}
        }

        Component {
            id: applicationIcon
            IconImage {
                property string failedSource
                asynchronous: true
                source: root.appIcon && root.appIcon !== failedSource ? root.appIcon : Quickshell.shellPath("assets/app-generic.svg")
                onStatusChanged: if (status === Image.Error) failedSource = root.appIcon
            }
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        spacing: Tokens.spacing.extraSmall

        RowLayout {
            Layout.fillWidth: true
            spacing: Tokens.spacing.small

            StyledText {
                Layout.fillWidth: true
                text: root.label
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font: root.master ? Tokens.font.body.builders.medium.weight(Font.Medium).build() : Tokens.font.body.small
            }

            StyledText {
                text: Strings.percentOne(root.level)
                color: root.muted ? Colours.palette.m3onSurfaceVariant : Colours.palette.m3primary
                font: Tokens.font.body.builders.small.weight(Font.Medium).build()
            }
        }

        Item {
            Layout.fillWidth: true
            implicitHeight: slider.implicitHeight * 3

            CustomMouseArea {
                enabled: root.master
                anchors.fill: parent
                acceptedButtons: Qt.NoButton

                function onWheel(event: WheelEvent): void {
                    Audio.scrollMixerVolume(root.modelData, event.angleDelta.y);
                }
            }

            StyledSlider {
                id: slider
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                implicitHeight: root.master ? Tokens.padding.medium : Tokens.padding.small
                to: Math.max(1, Audio.mixerMaxVolume)
                value: root.level
                stepSize: 0.01
                opacity: root.muted ? 0.5 : 1
                Accessible.name: root.label
                onInteraction: fraction => Audio.setMixerVolume(root.modelData, fraction * to)
                onMoved: Audio.setMixerVolume(root.modelData, value)

                Behavior on opacity {
                    Anim { type: Anim.DefaultEffects }
                }
            }
        }
    }

    IconButton {
        type: root.master ? IconButton.Tonal : IconButton.Text
        padding: Tokens.padding.small
        icon: root.microphone ? Icons.getMicVolumeIcon(root.level, root.muted) : Icons.getVolumeIcon(root.level, root.muted)
        label.animate: true
        inactiveOnColour: root.muted ? Colours.palette.m3error : Colours.palette.m3onSurfaceVariant
        Accessible.role: Accessible.Button
        Accessible.name: (root.muted ? Tr.tr("Unmute %1") : Tr.tr("Mute %1")).arg(root.label)
        Accessible.onPressAction: clicked()
        onClicked: Audio.setStreamMuted(root.modelData, !root.muted)
    }
}
