pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import qs.modules.bar as Sidebar
import qs.modules.bar.popouts as Popouts
import qs.services

ShellRoot {
    id: test

    property int phase: 0
    property bool failed: false

    function check(condition: bool, message: string): void {
        if (!condition) {
            console.log("HINT_FAIL " + message);
            failed = true;
        }
    }

    function finish(): void {
        console.log(failed ? "APP_HINT_FAILED" : "APP_HINT_PASSED");
        Qt.exit(failed ? 1 : 0);
    }

    FloatingWindow {
        id: win
        screen: Quickshell.screens[0]
        implicitWidth: 760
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

        Item {
            id: first
            y: 160
            height: 32
            property var hintContent: ({ title: "<b>ChatGPT</b>", detail: "workspace 1 on Monitor" })
        }

        Item {
            id: second
            y: 210
            height: 32
            property var hintContent: ({ title: "Second window", detail: "" })
        }

        Timer {
            interval: 150
            repeat: true
            running: true
            onTriggered: {
                const entry = bar.children.find(child => child.entryId === "apps");
                const apps = entry?.item;
                if (!apps || apps.hintAnchor === undefined) {
                    test.check(false, "real bar's RunningApps publishes in-shell hints");
                    test.finish();
                    return;
                }
                if (test.phase === 0) {
                    panel.content.detach("winfo");
                    test.check(panel.content.isDetached && panel.content.focus, "detached popout still owns keyboard focus");
                    panel.content.close();
                    test.check(!panel.content.isDetached && !panel.content.focus, "closing a detached popout releases focus");
                    // The isolated Windows session has no desktop windows; use the two fixture anchors below.
                    apps.visible = true;
                    apps.settings = { tooltip: "app", show: "all" };
                    test.check(apps.formatHint({ title: "Window title", appId: "example" })?.title === "example", "preserves app-name preference");
                    apps.settings = { tooltip: "title", show: "all" };
                    test.check(apps.formatHint({ title: "Window title", appId: "example" })?.title === "Window title", "preserves title preference");
                    apps.settings = { tooltip: "none", show: "all" };
                    test.check(apps.formatHint({ title: "Window title", appId: "example" }) === null, "preserves disabled preference");
                    apps.hintAnchor = first;
                } else if (test.phase === 1) {
                    test.check(!panel.content.hasCurrent, "does not open before the dwell delay");
                    apps.hintAnchor = second;
                } else if (test.phase === 2 || test.phase === 3) {
                    test.check(!panel.content.hasCurrent, "switching icons restarts the dwell delay");
                } else if (test.phase === 5) {
                    test.check(panel.content.hasCurrent && panel.content.currentName === "apphint", "opens in the real sidebar popout");
                    test.check(panel.content.current?.children[0]?.text === "Second window", "labels the hovered icon, not the previous one");
                    test.check(!panel.content.current?.children[1]?.visible, "missing workspace detail consumes no line");
                    test.check(Math.abs(panel.content.currentCenter - 226) < 1, "centers the tooltip on the app row");
                    test.check(!panel.content.focus, "the passive hint does not request keyboard focus");
                    second.y += 20;
                    test.check(Math.abs(panel.content.currentCenter - 246) < 1, "tracks an app row that moves during hover");
                    apps.hintAnchor = first;
                    test.check(!panel.content.hasCurrent, "previous hint closes immediately on crossing to a sibling");
                } else if (test.phase === 9) {
                    const label = panel.content.current?.children[0];
                    const detail = panel.content.current?.children[1];
                    test.check(label?.text === "<b>ChatGPT</b>" && label?.textFormat === Text.PlainText, "window title is plain text");
                    test.check(detail?.text === first.hintContent.detail && detail?.visible, "workspace and monitor stay visible");
                    first.hintContent = { title: "Updated title", detail: "workspace 2" };
                    test.check(label?.text === "Updated title", "updates a stationary hint if window details change");
                    const outgoingHint = panel.content.current;
                    panel.content.currentName = "lockstatus";
                    test.check(outgoingHint && !outgoingHint.visible, "no hint is drawn after interactive popout takes over input region");
                    apps.hintAnchor = null;
                    test.check(panel.content.hasCurrent && panel.content.currentName === "lockstatus", "stale hint exit leaves the new popout open");
                    panel.content.close();
                    test.finish();
                }
                ++test.phase;
            }
        }
    }
}
