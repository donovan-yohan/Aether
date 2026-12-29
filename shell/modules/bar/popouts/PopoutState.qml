import QtQuick

QtObject {
    property string currentName
    property bool hasCurrent
    property var appHint: null

    signal detachRequested(mode: string)
    signal audioDeviceRequested(input: bool)
}
