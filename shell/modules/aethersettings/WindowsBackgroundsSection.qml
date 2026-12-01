pragma ComponentBehavior: Bound

import QtQuick
import qs.components.filedialog as Dialogs
import qs.services as Cae

Column {
    id: section

    width: parent.width
    spacing: 8
    property string displayId

    function setDisplayStill(id: string, path: string): void {
        const stills = Object.assign({}, Cae.WinSettings.windowsDesktopStills || {});
        if (path)
            stills[id] = path;
        else
            delete stills[id];
        Cae.WinSettings.windowsDesktopStills = stills;
    }

    Dialogs.FileDialog {
        id: stillPicker

        title: "Choose a Windows desktop still"
        filterLabel: "Image files"
        filters: ["jpg", "jpeg", "png", "webp", "bmp"]
        onAccepted: path => {
            if (section.displayId)
                section.setDisplayStill(section.displayId, path);
        }
    }

    component StillRow: SettingRow {
        id: row

        property string still
        signal choose()
        signal clear()
        desc: still ? still.replace(/\\/g, "/").split("/").pop() : "Use Aether's wallpaper"
        reserved: actions.implicitWidth + 24

        Row {
            id: actions

            anchors.right: parent.right
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
            Btn { text: "Reset"; variant: "text"; visible: !!row.still; onClicked: row.clear() }
            Btn { text: "Choose still"; onClicked: row.choose() }
        }
    }

    SectionTitle {
        text: "Windows backgrounds"
        sub: "Save stills for Windows to show before Aether loads. Turning sync off leaves the last pictures in Windows."
    }
    ToggleRow {
        label: "Match the Windows desktop"
        desc: "Update Windows after you change Aether's wallpaper. Per-display stills need one Windows virtual desktop."
        checked: Cae.WinSettings.syncWindowsDesktop
        onToggled: value => Cae.WinSettings.syncWindowsDesktop = value
    }

    Repeater {
        model: section.visible && Cae.WinSettings.syncWindowsDesktop ? Cae.Wallpapers.windowsBackgroundDisplays : []
        StillRow {
            required property var modelData

            label: modelData.name || `Display ${modelData.number}`
            still: Cae.WinSettings.windowsDesktopStills?.[modelData.monitorPath] || ""
            onClear: section.setDisplayStill(modelData.monitorPath, "")
            onChoose: {
                section.displayId = modelData.monitorPath;
                stillPicker.open();
            }
        }
    }
    Btn {
        text: "Sync now"
        sym: "sync"
        enabled: Cae.Wallpapers.windowsSyncAvailable && !Cae.Wallpapers.windowsDesktopBusy
            && !Cae.Wallpapers.wallpaperSaving && !!Cae.Wallpapers.committedWallpaper && Cae.WinSettings.syncWindowsDesktop
        onClicked: Cae.Wallpapers.syncWindowsNow()
    }
    T {
        kind: "reading"
        width: parent.width
        visible: !!text
        wrapMode: Text.WordWrap
        text: Cae.Wallpapers.windowsDesktopStatus
        color: M3.inkDim
    }
    T {
        kind: "reading"
        width: parent.width
        wrapMode: Text.WordWrap
        text: "Uses Aether’s saved still once. The lock screen won’t follow wallpaper changes or workspace switches."
        color: M3.inkDim
    }
    Btn {
        text: "Set Windows lock screen"
        sym: "lock"
        enabled: Cae.Wallpapers.canSetWindowsLockScreen
        onClicked: Cae.Wallpapers.setWindowsLockScreen()
    }
    T {
        kind: "reading"
        width: parent.width
        visible: !!text
        wrapMode: Text.WordWrap
        text: Cae.Wallpapers.windowsLockStatus
        color: M3.inkDim
    }
}
