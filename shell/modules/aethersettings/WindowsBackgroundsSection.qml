pragma ComponentBehavior: Bound

import QtQuick
import qs.components.filedialog as Dialogs
import qs.services as Cae

Column {
    id: section

    width: parent.width
    spacing: 8
    property string displayId
    property bool choosingLockStill

    function setDisplayStill(id: string, path: string): void {
        const stills = Object.assign({}, Cae.WinSettings.windowsDesktopStills || {});
        if (path)
            stills[id] = path;
        else
            delete stills[id];
        Cae.WinSettings.windowsDesktopStills = stills;
        Cae.Wallpapers.queueWindowsBackgrounds();
    }

    Dialogs.FileDialog {
        id: stillPicker

        title: "Choose a Windows background still"
        filterLabel: "Image files"
        filters: ["jpg", "jpeg", "png", "webp", "bmp"]
        onAccepted: path => {
            if (section.choosingLockStill) {
                Cae.WinSettings.windowsLockStill = path;
                Cae.Wallpapers.queueWindowsBackgrounds();
            } else if (section.displayId) {
                section.setDisplayStill(section.displayId, path);
            }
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
        onToggled: value => {
            Cae.WinSettings.syncWindowsDesktop = value;
            if (value)
                Cae.Wallpapers.queueWindowsBackgrounds();
        }
    }
    ToggleRow {
        label: "Match the Windows lock screen"
        desc: "Update the native Windows lock screen in Picture mode. Animation and widgets stay in Aether."
        checked: Cae.WinSettings.syncWindowsLockScreen
        onToggled: value => {
            Cae.WinSettings.syncWindowsLockScreen = value;
            if (value)
                Cae.Wallpapers.queueWindowsBackgrounds();
        }
    }
    Repeater {
        model: section.visible && Cae.WinSettings.syncWindowsDesktop ? Cae.Wallpapers.windowsBackgroundDisplays : []
        StillRow {
            required property var modelData

            label: modelData.name || `Display ${modelData.number}`
            still: Cae.WinSettings.windowsDesktopStills?.[modelData.monitorPath] || ""
            onClear: section.setDisplayStill(modelData.monitorPath, "")
            onChoose: {
                section.choosingLockStill = false;
                section.displayId = modelData.monitorPath;
                stillPicker.open();
            }
        }
    }
    StillRow {
        visible: Cae.WinSettings.syncWindowsLockScreen
        label: "Lock screen still"
        still: Cae.WinSettings.windowsLockStill
        onClear: {
            Cae.WinSettings.windowsLockStill = "";
            Cae.Wallpapers.queueWindowsBackgrounds();
        }
        onChoose: {
            section.choosingLockStill = true;
            stillPicker.open();
        }
    }
    Btn {
        text: "Sync now"
        sym: "sync"
        enabled: !Cae.Wallpapers.windowsSyncBusy && !!Cae.Wallpapers.committedWallpaper
            && (Cae.WinSettings.syncWindowsDesktop || Cae.WinSettings.syncWindowsLockScreen)
        onClicked: Cae.Wallpapers.queueWindowsBackgrounds()
    }
    T {
        kind: "reading"
        width: parent.width
        visible: !!text
        wrapMode: Text.WordWrap
        text: Cae.Wallpapers.windowsSyncStatus
        color: M3.inkDim
    }
}
