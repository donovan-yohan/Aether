import QtQuick
import Caelestia.Config

Column {
    SectionTitle {
        text: "Opening apps"
        sub: "Enter or click an app in the Caelestia launcher. Open here applies only to one launch."
    }
    SegRow {
        label: "Closed app"
        options: [{ value: "here", label: "Open here" }, { value: "normal", label: "Normal placement" }]
        current: GlobalConfig.launcher.openClosedHere ? "here" : "normal"
        onChosen: v => GlobalConfig.launcher.openClosedHere = v === "here"
    }
    SegRow {
        label: "Running multi-window app"
        options: [{ value: "new", label: "New here" }, { value: "visit", label: "Visit existing" }]
        current: GlobalConfig.launcher.openMultiNewHere ? "new" : "visit"
        onChosen: v => GlobalConfig.launcher.openMultiNewHere = v === "new"
    }
    SegRow {
        label: "Running single-instance app"
        options: [{ value: "visit", label: "Visit existing" }, { value: "stay", label: "Stay and notify" }]
        current: GlobalConfig.launcher.openSingleVisit ? "visit" : "stay"
        onChosen: v => GlobalConfig.launcher.openSingleVisit = v === "visit"
    }
}
