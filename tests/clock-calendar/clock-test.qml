pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import M3Shapes
import qs.modules.bar as Sidebar
import qs.modules.bar.popouts as Popouts
import qs.modules.dashboard.dash as Dashboard
import qs.services

ShellRoot {
    id: test

    property int phase: 0
    property bool failed: false

    property int todayMonth
    property int todayYear
    property date dashboardDate

    function check(condition: bool, message: string): void {
        if (!condition) {
            console.log("CLOCK_FAIL " + message);
            failed = true;
        }
    }

    function finish(): void {
        console.log(failed ? "CLOCK_CALENDAR_FAILED" : "CLOCK_CALENDAR_PASSED");
        Qt.exit(failed ? 1 : 0);
    }

    function find(item: Item, matches: var): Item {
        if (matches(item))
            return item;
        for (const child of item.children) {
            const result = find(child, matches);
            if (result)
                return result;
        }
        return null;
    }

    FloatingWindow {
        id: win
        screen: Quickshell.screens[0]
        implicitWidth: 1000
        implicitHeight: 860
        visible: true

        Sidebar.Bar {
            id: bar
            width: 56
            height: parent.height
            screen: win.screen
            screenState: ShellState.forScreen(win.screen)
            popouts: panel.content
            fullscreen: false
        }

        Popouts.ClipWrapper {
            id: panel
            anchors.left: bar.right
            width: implicitWidth
            height: implicitHeight
            screen: win.screen
            borderThickness: 0
        }

        Dashboard.CalendarCard {
            id: reference
            x: 570
            y: 60
            width: 336
            screenState: bar.screenState
        }

        Timer {
            interval: 450
            repeat: true
            running: true
            onTriggered: {
                const clock = bar.children.find(child => child.entryId === "clock");
                if (!clock) {
                    test.check(false, "real sidebar clock was instantiated");
                    test.finish();
                    return;
                }
                const card = panel.content.current;
                const calendar = card?.children.find(child => child.showDate !== undefined);
                if (test.phase === 0) {
                    const now = new Date();
                    test.todayMonth = now.getMonth();
                    test.todayYear = now.getFullYear();
                    test.dashboardDate = reference.screenState.dashboardDate;
                    const position = clock.y + clock.height / 2;
                    bar.checkPopout(position);
                    test.check(panel.content.hasCurrent && panel.content.currentName === "calendar", "hover routing selects the calendar");
                    test.check(Math.abs(panel.content.currentCenter - position) < 1, "aligned to the clock's center");
                } else if (test.phase === 1) {
                    test.check(card?.objectName === reference.objectName, "sidebar uses the actual dashboard calendar card");
                    test.check(!!calendar, "calendar content is the dashboard Calendar component");
                    if (!calendar) {
                        test.finish();
                        return;
                    }
                    test.check(card.width === reference.width && card.height === reference.height && card.radius === reference.radius && card.color === reference.color,
                               "hover and dashboard render the same card geometry and surface");
                    test.check(panel.y >= 0 && panel.y + panel.height <= win.height, "full calendar fits within the window");
                    test.check(calendar.currMonth === test.todayMonth && calendar.currYear === test.todayYear, "starts on the current month");
                    const marker = test.find(calendar, child => child.shape === MaterialShape.Sunny);
                    test.check(!!marker && marker.opacity === 1 && marker.width > 0, "uses the live Sunny today marker");
                } else if (test.phase === 2) {
                    const next = new Date(test.todayYear, test.todayMonth + 1, 1);
                    calendar.showDate(next);
                    test.check(calendar.nonAnimCurrMonth === next.getMonth(), "hover calendar can navigate months");
                    test.check(reference.screenState.dashboardDate.getTime() === test.dashboardDate.getTime(), "hover navigation leaves dashboard state alone");
                    bar.checkPopout(-1);
                    test.check(!panel.content.hasCurrent, "leaving the clock for a gap dismisses the calendar");
                    bar.checkPopout(clock.y + clock.height / 2);
                } else if (test.phase === 3) {
                    test.check(calendar?.nonAnimCurrMonth === test.todayMonth && calendar?.nonAnimCurrYear === test.todayYear,
                               "immediate re-entry after browsing opens the current month");
                    bar.checkPopout(-1);
                } else if (test.phase === 4) {
                    bar.checkPopout(clock.y + clock.height / 2);
                } else {
                    test.check(calendar?.currMonth === test.todayMonth && calendar?.currYear === test.todayYear, "reopening starts on today's month");
                    test.finish();
                }
                ++test.phase;
            }
        }
    }
}
