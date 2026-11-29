pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Windows as Win
import Caelestia.Config
import qs.services

Scope {
    id: root

    property var edgeCursor: null

    // Observe the hover area without making it intercept clicks.
    Timer {
        interval: 32
        repeat: true
        triggeredOnStart: true
        running: Screens.screens.some(screen => {
            const config = GlobalConfig.forScreen(screen.name);
            return config.sidebar.showOnHover
                || (WinSettings.dashboardHoverTracking && config.dashboard.enabled && config.dashboard.showOnHover);
        })
        onRunningChanged: if (!running) root.edgeCursor = null
        onTriggered: {
            const pos = Win.Input.cursorPosition();
            const previous = root.edgeCursor;
            if (!previous || previous.screen !== pos.screen || previous.x !== pos.x || previous.y !== pos.y)
                root.edgeCursor = pos;
        }
    }

    Variants {
        model: Screens.screens

        Scope {
            id: scope

            required property ShellScreen modelData

            Exclusions {
                screen: scope.modelData
                bar: content.bar
            }

            ContentWindow {
                id: content

                screen: scope.modelData
                edgeCursor: root.edgeCursor
            }
        }
    }
}
