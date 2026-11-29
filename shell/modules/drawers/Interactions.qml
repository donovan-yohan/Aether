import QtQuick
import QtQuick.Controls
import Quickshell
import Quickshell.Windows as Win
import Caelestia.Config
import qs.components
import qs.components.controls
import qs.modules.bar as Bar
import qs.modules.bar.popouts as BarPopouts
import qs.services

CustomMouseArea {
    id: root

    required property ShellScreen screen
    required property BarPopouts.Wrapper popouts
    required property ScreenState screenState
    required property Panels panels
    required property Bar.BarWrapper bar
    required property real borderThickness
    required property bool fullscreen
    required property var edgeCursor

    property point dragStart
    property bool dashboardShortcutActive
    property bool osdShortcutActive
    property bool utilitiesShortcutActive
    property bool sidebarShortcutActive

    readonly property bool dashboardHoverTracked: WinSettings.dashboardHoverTracking && edgeCursor !== null
    readonly property bool dashboardPointerInside: dashboardHoverTracked
        ? inDashboardHoverZone(edgeCursor)
        : inTopPanel(panels.dashboard, mouseX, mouseY, 0)
    readonly property bool dashboardHoverInside: dashboardHoverTracked && dashboardPointerInside
        && Config.dashboard.enabled && Config.dashboard.showOnHover && !fullscreen && !popouts.isDetached

    readonly property bool rightHoverEnabled: Config.sidebar.showOnHover && !fullscreen && !popouts.isDetached
    readonly property bool pointerOnScreen: edgeCursor !== null && edgeCursor.screen === screen.name
    readonly property string rightHoverTarget: rightHoverEnabled && !pressed && pointerOnScreen
        ? rightDrawerAt(edgeCursor) : ""
    readonly property bool sidebarHoverRetained: rightHoverTarget === "sidebar"
        || (pointerOnScreen && inSidebarPanels(edgeCursor.x, edgeCursor.y))
    readonly property bool osdHoverRetained: rightHoverTarget === "osd"
        || (pointerOnScreen && inRightPanel(panels.osdWrapper, edgeCursor.x, edgeCursor.y))
    readonly property bool utilitiesHoverRetained: rightHoverTarget === "utilities"
        || (pointerOnScreen && inBottomPanel(panels.utilities, edgeCursor.x, edgeCursor.y, true))

    onRightHoverTargetChanged: {
        if (rightHoverTarget === "")
            rightDwell.stop();
        else
            rightDwell.restart();
    }

    onSidebarHoverRetainedChanged: {
        if (!sidebarHoverRetained && rightHoverEnabled && !sidebarShortcutActive && !pressed)
            screenState.sidebar = false;
    }

    onOsdHoverRetainedChanged: {
        if (osdHoverRetained && screenState.osd)
            osdShortcutActive = false;
        else if (rightHoverEnabled && !osdShortcutActive && !pressed)
            screenState.osd = false;
    }

    onUtilitiesHoverRetainedChanged: {
        if (utilitiesHoverRetained && screenState.utilities)
            utilitiesShortcutActive = false;
        else if (rightHoverEnabled && !utilitiesShortcutActive && !pressed)
            screenState.utilities = false;
    }

    Binding {
        target: root.panels.osd
        property: "hovered"
        value: root.screenState.osd && (root.edgeCursor !== null
            ? root.osdHoverRetained
            : root.containsMouse && root.inRightPanel(root.panels.osdWrapper, root.mouseX, root.mouseY))
    }

    Timer {
        id: rightDwell

        interval: Math.max(0, WinSettings.sidebarHoverDelayMs)
        onTriggered: {
            const target = root.rightHoverTarget;
            if (target !== "" && root.rightDrawerAt(Win.Input.cursorPosition()) === target)
                root.openRightDrawer(target);
        }
    }

    function openRightDrawer(drawer: string): void {
        if (drawer === "sidebar" && screenState.dashboard && dashboardPointerInside)
            return;
        if (drawer !== "sidebar" && (screenState.sidebar || screenState.session))
            return;
        if (drawer === "osd" && screenState.utilities)
            return;

        screenState[drawer] = true;
        switch (drawer) {
        case "sidebar":
            sidebarShortcutActive = false;
            break;
        case "osd":
            osdShortcutActive = false;
            break;
        case "utilities":
            utilitiesShortcutActive = false;
            break;
        }
    }

    onDashboardHoverInsideChanged: {
        if (!dashboardHoverInside) {
            dashboardDwell.stop();
            if (dashboardHoverTracked && !dashboardShortcutActive && !pressed && !popouts.isDetached)
                screenState.dashboard = false;
        } else if (screenState.dashboard) {
            dashboardShortcutActive = false;
        } else if (!pressed) {
            dashboardDwell.start();
        }
    }

    Timer {
        id: dashboardDwell

        interval: Math.max(0, WinSettings.dashboardHoverDelayMs)
        onTriggered: {
            if (root.dashboardHoverInside && !root.pressed && root.rightHoverTarget !== "sidebar"
                && !(root.screenState.sidebar && root.sidebarHoverRetained)
                && root.inDashboardHoverZone(Win.Input.cursorPosition()))
                root.screenState.dashboard = true;
        }
    }

    function inDashboardHoverZone(pos: var): bool {
        return pos.screen === screen.name && inTopPanel(panels.dashboard, pos.x, pos.y,
            Math.max(0, WinSettings.dashboardHoverInset));
    }

    function rightDrawerAt(pos: var): string {
        if (pos.screen !== screen.name)
            return "";
        const depth = Math.max(Config.border.minThickness, borderThickness) + Math.max(0, WinSettings.sidebarHoverInset);
        const nearRight = pos.x > width - depth;
        const nearBottom = pos.y > height - depth;
        const insideBottomCorner = nearRight && pos.y > height - depth - Config.border.rounding;
        if (Config.utilities.enabled && (insideBottomCorner || (nearBottom && withinPanelWidth(panels.utilities, pos.x, pos.y))))
            return "utilities";
        if (!nearRight)
            return "";
        const sidebarBottom = Math.max(Config.sidebar.minHoverThreshold, panels.notifications.y + panels.notifications.height + borderThickness);
        if (Config.sidebar.enabled && pos.y <= sidebarBottom)
            return "sidebar";
        if (Config.osd.enabled && WinSettings.mixOsd === "caelestia"
            && Math.abs(pos.y - height / 2) <= Math.max(Config.border.minThickness, Config.border.rounding))
            return "osd";
        return "";
    }

    function inSidebarPanels(x: real, y: real): bool {
        return inRightPanel(panels.sidebar, x, y) || inRightPanel(panels.sessionWrapper, x, y) || inRightPanel(panels.utilities, x, y);
    }

    function withinPanelHeight(panel: Item, x: real, y: real): bool {
        const panelY = root.borderThickness + panel.y;
        return y >= panelY - Config.border.rounding && y <= panelY + panel.height + Config.border.rounding;
    }

    function withinPanelWidth(panel: Item, x: real, y: real): bool {
        const panelX = bar.implicitWidth + panel.x;
        return x >= panelX - Config.border.rounding && x <= panelX + panel.width + Config.border.rounding;
    }

    function inLeftPanel(panel: Item, x: real, y: real): bool {
        return x < bar.implicitWidth + panel.x + panel.width && withinPanelHeight(panel, x, y);
    }

    function inRightPanel(panel: Item, x: real, y: real): bool {
        return x > Math.min(width - Config.border.minThickness, bar.implicitWidth + panel.x) && withinPanelHeight(panel, x, y);
    }

    function inTopPanel(panel: Item, x: real, y: real, inset: real): bool {
        const panelHeight = panel.height * (1 - (panel.offsetScale ?? 0)); // qmllint disable missing-property
        const edgeDepth = Math.max(Config.border.minThickness, Config.border.thickness) + inset;
        return y < Math.max(edgeDepth, Config.border.thickness + panelHeight) && withinPanelWidth(panel, x, y);
    }

    function inBottomPanel(panel: Item, x: real, y: real, isCorner = false): bool {
        const panelHeight = panel.height * (1 - (panel.offsetScale ?? 0)); // qmllint disable missing-property
        return y > height - Math.max(Config.border.minThickness, Config.border.thickness + panelHeight) - (isCorner ? Config.border.rounding : 0) && withinPanelWidth(panel, x, y);
    }

    function onWheel(event: WheelEvent): void {
        if (fullscreen)
            return;
        if (event.x < bar.implicitWidth) {
            bar.handleWheel(event.y, event.angleDelta);
        }
    }

    anchors.fill: parent
    acceptedButtons: fullscreen ? Qt.NoButton : Qt.AllButtons
    hoverEnabled: true

    onPressed: event => dragStart = Qt.point(event.x, event.y)
    onContainsMouseChanged: {
        if (!containsMouse) {
            // Only hide if not activated by shortcut
            if (!osdShortcutActive && !osdHoverRetained)
                screenState.osd = false;

            if (!dashboardShortcutActive && !dashboardHoverInside)
                screenState.dashboard = false;

            if (!utilitiesShortcutActive && !utilitiesHoverRetained)
                screenState.utilities = false;

            if (!popouts.currentName.startsWith("traymenu") || ((popouts.current as StackView)?.depth ?? 0) <= 1) {
                popouts.hasCurrent = false;
                bar.closeTray();
            }

            if (Config.bar.showOnHover)
                bar.isHovered = false;

            if (Config.sidebar.showOnHover && !sidebarShortcutActive && !sidebarHoverRetained)
                screenState.sidebar = false;
        }
    }

    onPositionChanged: event => {
        if (popouts.isDetached)
            return;

        const x = event.x;
        const y = event.y;
        const dragX = x - dragStart.x;
        const dragY = y - dragStart.y;

        if (fullscreen)
            return;

        // Show bar in non-exclusive mode on hover
        if (!screenState.bar && Config.bar.showOnHover && x < bar.clampedWidth)
            bar.isHovered = true;

        // Show/hide bar on drag
        if (pressed && dragStart.x < bar.clampedWidth) {
            if (dragX > Config.bar.dragThreshold)
                screenState.bar = true;
            else if (dragX < -Config.bar.dragThreshold)
                screenState.bar = false;
        }

        if (panels.sidebar.offsetScale === 1) {
            const showSidebar = pressed && dragStart.x > Math.min(width - Config.border.minThickness, bar.implicitWidth + panels.sidebar.x);

            // Show/hide session on drag
            if (pressed && inRightPanel(panels.sessionWrapper, dragStart.x, dragStart.y) && withinPanelHeight(panels.sessionWrapper, x, y)) {
                if (dragX < -Config.session.dragThreshold)
                    screenState.session = true;
                else if (dragX > Config.session.dragThreshold)
                    screenState.session = false;

                // Show sidebar on drag if in session area and session is nearly fully visible
                if (showSidebar && panels.session.offsetScale <= 0 && dragX < -Config.sidebar.dragThreshold)
                    screenState.sidebar = true;
            } else if (showSidebar && dragX < -Config.sidebar.dragThreshold) {
                // Show sidebar on drag if not in session area
                screenState.sidebar = true;
            }
        } else {
            const outOfSidebar = x < width - panels.sidebar.width * (1 - panels.sidebar.offsetScale);
            // Show/hide session on drag
            if (pressed && outOfSidebar && inRightPanel(panels.sessionWrapper, dragStart.x, dragStart.y) && withinPanelHeight(panels.sessionWrapper, x, y)) {
                if (dragX < -Config.session.dragThreshold)
                    screenState.session = true;
                else if (dragX > Config.session.dragThreshold)
                    screenState.session = false;
            }

            // Hide sidebar on drag
            if (pressed && inRightPanel(panels.sidebar, dragStart.x, 0) && dragX > Config.sidebar.dragThreshold)
                screenState.sidebar = false;
        }

        // Show launcher on hover, or show/hide on drag if hover is disabled
        if (Config.launcher.showOnHover) {
            if (!screenState.launcher && inBottomPanel(panels.launcher, x, y))
                screenState.launcher = true;
        } else if (pressed && inBottomPanel(panels.launcher, dragStart.x, dragStart.y) && withinPanelWidth(panels.launcher, x, y)) {
            if (dragY < -Config.launcher.dragThreshold)
                screenState.launcher = true;
            else if (dragY > Config.launcher.dragThreshold)
                screenState.launcher = false;
        }

        if (!dashboardHoverTracked) {
            const showDashboard = Config.dashboard.showOnHover && (screenState.dashboard || rightHoverTarget !== "sidebar")
                && !(screenState.sidebar && sidebarHoverRetained) && inTopPanel(panels.dashboard, x, y, 0);
            if (!dashboardShortcutActive)
                screenState.dashboard = showDashboard;
            else if (showDashboard)
                dashboardShortcutActive = false;
        }

        // Show/hide dashboard on drag (for touchscreen devices)
        if (pressed && inTopPanel(panels.dashboard, dragStart.x, dragStart.y, 0) && withinPanelWidth(panels.dashboard, x, y)) {
            if (dragY > Config.dashboard.dragThreshold)
                screenState.dashboard = true;
            else if (dragY < -Config.dashboard.dragThreshold)
                screenState.dashboard = false;
        }

        // Show popouts on hover
        if (x < bar.implicitWidth) {
            bar.checkPopout(y);
        } else if ((!popouts.currentName.startsWith("traymenu") || ((popouts.current as StackView)?.depth ?? 0) <= 1) && !inLeftPanel(panels.popoutsWrapper, x, y)) {
            popouts.hasCurrent = false;
            bar.closeTray();
        }
    }

    // Monitor individual visibility changes
    Connections {
        function onLauncherChanged() {
            // If launcher is hidden, clear shortcut flags for dashboard and OSD
            if (!root.screenState.launcher) {
                root.dashboardShortcutActive = false;
                root.osdShortcutActive = false;
                root.utilitiesShortcutActive = false;
                root.sidebarShortcutActive = false;

                // Also hide dashboard and OSD if they're not being hovered
                const inDashboardArea = root.dashboardPointerInside;
                const inOsdArea = root.edgeCursor !== null
                    ? root.osdHoverRetained
                    : root.containsMouse && root.inRightPanel(root.panels.osdWrapper, root.mouseX, root.mouseY);

                if (!inDashboardArea) {
                    root.screenState.dashboard = false;
                }
                if (!inOsdArea) {
                    root.screenState.osd = false;
                }
            }
        }

        function onDashboardChanged() {
            if (root.screenState.dashboard) {
                // Dashboard became visible, immediately check if this should be shortcut mode
                const inDashboardArea = root.dashboardPointerInside;
                if (!inDashboardArea) {
                    root.dashboardShortcutActive = true;
                }
            } else {
                // Dashboard hidden, clear shortcut flag
                root.dashboardShortcutActive = false;
            }
        }

        function onOsdChanged() {
            if (root.screenState.osd) {
                // OSD became visible, immediately check if this should be shortcut mode
                const inOsdArea = root.edgeCursor !== null
                    ? root.osdHoverRetained
                    : root.containsMouse && root.inRightPanel(root.panels.osdWrapper, root.mouseX, root.mouseY);
                if (!inOsdArea) {
                    root.osdShortcutActive = true;
                }
            } else {
                // OSD hidden, clear shortcut flag
                root.osdShortcutActive = false;
            }
        }

        function onUtilitiesChanged() {
            if (root.screenState.utilities) {
                // Utilities became visible, immediately check if this should be shortcut mode
                const inUtilitiesArea = root.edgeCursor !== null
                    ? root.utilitiesHoverRetained
                    : root.containsMouse && root.inBottomPanel(root.panels.utilities, root.mouseX, root.mouseY);
                if (!inUtilitiesArea) {
                    root.utilitiesShortcutActive = true;
                }
            } else {
                // Utilities hidden, clear shortcut flag
                root.utilitiesShortcutActive = false;
            }
        }

        function onSidebarChanged() {
            if (root.screenState.sidebar) {
                // Sidebar became visible, immediately check if this should be shortcut mode
                const inSidebarArea = root.edgeCursor !== null
                    ? root.sidebarHoverRetained
                    : root.containsMouse && root.inSidebarPanels(root.mouseX, root.mouseY);
                if (!inSidebarArea)
                    root.sidebarShortcutActive = true;
            } else {
                // Sidebar hidden, clear shortcut flag
                root.sidebarShortcutActive = false;
            }
        }

        target: root.screenState
    }
}
