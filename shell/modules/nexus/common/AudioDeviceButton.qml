pragma ComponentBehavior: Bound

import QtQuick
import Quickshell.Services.Pipewire
import Caelestia.Config
import Caelestia.I18n
import qs.services

RowButton {
    id: root

    required property bool inputDevice
    property bool shortcut
    property bool expanded
    readonly property PwNode device: inputDevice ? Audio.source : Audio.sink
    readonly property string role: inputDevice ? Tr.trCtx("Input device", "audio input device") : Tr.trCtx("Output device", "audio output device")

    icon: inputDevice ? "mic" : /headphone|headset/i.test(text) ? "headphones" : "speaker"
    text: device?.description || device?.name || (inputDevice ? Tr.tr("No input device") : Tr.tr("No output device"))
    label.wrapMode: Text.Wrap
    label.maximumLineCount: 2
    label.font: shortcut ? Tokens.font.label.medium : Tokens.font.body.small
    trailingIcon: shortcut ? "chevron_right" : expanded ? "expand_less" : "expand_more"
    color: expanded ? Colours.palette.m3secondaryContainer : Colours.tPalette.m3surfaceContainer

    Accessible.role: Accessible.Button
    Accessible.name: `${role}: ${text}`
    Accessible.onPressAction: root.clicked(null)
}
