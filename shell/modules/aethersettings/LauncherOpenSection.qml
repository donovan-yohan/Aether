import QtQuick
import Caelestia.Config

Column {
    function resetChoices(): void {
        for (const key of ["closedAction", "multiWindowAction", "singleInstanceAction"])
            GlobalConfig.launcher.resetOption(key);
    }
    SectionTitle {
        text: "Opening apps"
        sub: "Enter or click uses these defaults. Open uses the app’s own behavior. Open here brings a verified single window here."
    }
    SegRow {
        label: "Closed app"
        options: [{ value: "here", label: "Open here" }, { value: "open", label: "Open" }]
        current: GlobalConfig.launcher.closedAction
        onChosen: v => GlobalConfig.launcher.closedAction = v
    }
    SegRow {
        label: "Running multi-window app"
        options: [{ value: "here", label: "Open here" }, { value: "open", label: "Open" }, { value: "visit", label: "Go to existing" }]
        current: GlobalConfig.launcher.multiWindowAction
        onChosen: v => GlobalConfig.launcher.multiWindowAction = v
    }
    SegRow {
        label: "Running single-instance app"
        options: [{ value: "visit", label: "Go to existing" }, { value: "open", label: "Open" }, { value: "here", label: "Open here" }]
        current: GlobalConfig.launcher.singleInstanceAction
        onChosen: v => GlobalConfig.launcher.singleInstanceAction = v
    }
    Btn { objectName: "resetOpeningDefaults"; text: "Reset opening defaults"; onClicked: parent.resetChoices() }
}
