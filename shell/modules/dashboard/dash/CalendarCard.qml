pragma ComponentBehavior: Bound

import QtQuick
import Caelestia.Config
import qs.components
import qs.services

StyledRect {
    id: root

    property alias screenState: calendar.screenState

    objectName: "dashboardCalendarCard"
    implicitHeight: calendar.implicitHeight
    color: Colours.tPalette.m3surfaceContainer
    radius: Tokens.rounding.extraLarge

    Calendar {
        id: calendar
    }
}
