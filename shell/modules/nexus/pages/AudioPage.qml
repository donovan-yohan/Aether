pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import Caelestia.Config
import Caelestia.I18n
import qs.components
import qs.components.widgets
import qs.modules.nexus
import qs.modules.nexus.common
import qs.services

PageBase {
    id: root

    title: Tr.tr("Audio")

    component Endpoint: ColumnLayout {
        id: endpoint

        required property bool inputDevice
        readonly property int picker: inputDevice ? NexusState.InputPicker : NexusState.OutputPicker

        Layout.fillWidth: true
        Layout.alignment: Qt.AlignTop
        spacing: Tokens.spacing.extraSmall / 2

        Repeater {
            id: devices
            model: ScriptModel {
                values: selector.device?.ready && selector.device.audio ? [selector.device] : []
            }

            ConnectedRect {
                id: control
                required property PwNode modelData

                Layout.fillWidth: true
                first: true
                implicitHeight: channel.implicitHeight + Tokens.padding.large * 2

                MixerChannel {
                    id: channel
                    anchors.fill: parent
                    anchors.margins: Tokens.padding.large
                    modelData: control.modelData
                    label: endpoint.inputDevice ? Tr.trCtx("Input", "audio input") : Tr.trCtx("Output", "audio output")
                }
            }
        }

        AudioDeviceButton {
            id: selector
            first: devices.count === 0
            last: true
            inputDevice: endpoint.inputDevice
            expanded: root.nState.audioPicker === endpoint.picker
            onClicked: root.nState.audioPicker = expanded ? NexusState.NoPicker : endpoint.picker
        }
    }

    ColumnLayout {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        width: root.cappedWidth
        spacing: Tokens.spacing.extraSmall / 2

        GridLayout {
            Layout.fillWidth: true
            columns: root.cappedWidth >= 2 * Tokens.sizes.bar.audioWidth + columnSpacing ? 2 : 1
            uniformCellWidths: true
            columnSpacing: Tokens.spacing.medium
            rowSpacing: Tokens.spacing.medium

            Endpoint { inputDevice: false }
            Endpoint { inputDevice: true }
        }

        Loader {
            Layout.fillWidth: true
            Layout.topMargin: Tokens.spacing.small
            active: root.nState.audioPicker !== NexusState.NoPicker
            visible: active

            sourceComponent: AudioDeviceList {
                readonly property bool input: root.nState.audioPicker === NexusState.InputPicker
                first: true
                nodes: input ? Audio.sources : Audio.sinks
                currentId: (input ? Audio.source : Audio.sink)?.id ?? -1
                iconName: input ? "mic" : "speaker"
                placeholderIcon: input ? "mic_off" : "speaker"
                placeholderText: input ? Tr.trCtx("No input devices", "no audio inputs") : Tr.trCtx("No output devices", "no audio outputs")
                onSelected: node => {
                    if (!node || !nodes.includes(node))
                        return;
                    if (node.id !== currentId) {
                        if (input)
                            Audio.setAudioSource(node);
                        else
                            Audio.setAudioSink(node);
                    }
                    root.nState.audioPicker = NexusState.NoPicker;
                }

                Anim on opacity {
                    from: 0
                    to: 1
                    type: Anim.DefaultEffects
                }
            }
        }

        SectionHeader { text: Tr.tr("App volumes") }

        ConnectedRect {
            Layout.fillWidth: true
            implicitHeight: apps.implicitHeight + Tokens.padding.largeIncreased * 2
            first: true
            last: true

            AppMixer {
                id: apps
                anchors.fill: parent
                anchors.margins: Tokens.padding.largeIncreased
                spacing: Tokens.spacing.large
            }
        }
    }
}
