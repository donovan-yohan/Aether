pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Caelestia.Config
import Caelestia.I18n
import qs.modules.nexus.common
import qs.services

PageBase {
    id: root

    title: Tr.tr("Sidebar")
    isSubPage: true

    ColumnLayout {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        width: root.cappedWidth
        spacing: Tokens.spacing.extraSmall / 2

        SectionHeader {
            first: true
            text: Tr.tr("General")
        }

        ToggleRow {
            first: true
            text: Tr.trCtx("Enabled", "toggle label")
            checked: Config.sidebar.enabled
            onToggled: GlobalConfig.sidebar.enabled = checked
        }

        ToggleRow {
            text: Tr.tr("Show on hover")
            subtext: Tr.tr("Open panels along the right edge")
            checked: Config.sidebar.showOnHover
            onToggled: GlobalConfig.sidebar.showOnHover = checked
        }

        StepperRow {
            label: Tr.tr("Hover distance (px)")
            subtext: Tr.tr("Extend all three hover zones inward from the edge")
            value: WinSettings.sidebarHoverInset
            from: 0
            to: 200
            onMoved: v => WinSettings.sidebarHoverInset = v
        }

        StepperRow {
            label: Tr.tr("Hover delay (ms)")
            subtext: Tr.tr("Time the pointer must stay in a right-edge hover zone")
            value: WinSettings.sidebarHoverDelayMs
            from: 0
            to: 3000
            onMoved: v => WinSettings.sidebarHoverDelayMs = v
        }

        StepperRow {
            last: true
            label: Tr.tr("Drag threshold")
            subtext: Tr.tr("Pixels dragged before the sidebar opens")
            value: Config.sidebar.dragThreshold
            from: 0
            to: 200
            stepSize: 5
            onMoved: v => GlobalConfig.sidebar.dragThreshold = v
        }
    }
}
