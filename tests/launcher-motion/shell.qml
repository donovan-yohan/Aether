import QtQuick
import Quickshell
import qs.modules.launcher
import qs.modules.aethersettings as Theme

ShellRoot {
    id: test

    property bool failed: false
    property int step: 0
    property real peakWidth: 0
    property real dashboardProgress: 0
    property int springSamples: 0
    property bool staggerSeen: false
    property bool leftToRightSeen: false
    property bool earlyPointerChecked: false
    property int invoked: 0
    property var actions: Array.from({ length: 7 }, (_, i) => ({
        label: "Action " + i, icon: "open_in_new", shortcut: "Enter", invoke: () => ++test.invoked
    }))

    function check(condition, message): void {
        if (!condition) {
            failed = true;
            console.log("MENU_FAIL " + message);
        }
    }

    // Reference the installed AetherDash.qml opening, independently of the menu code.
    NumberAnimation {
        id: dashboardSpring
        target: test
        property: "dashboardProgress"
        from: 0
        to: 1
        duration: 460
        easing.type: Easing.OutBack
        easing.overshoot: 1.1
    }

    FloatingWindow {
        implicitWidth: 640
        implicitHeight: 420
        visible: true

        Item {
            id: anchor
            x: 80
            y: 70
            width: 120
            height: 40
        }

        ResultMenu {
            id: menu
            availableHeight: 320
            bottomEdge: 400
        }

        Timer {
            interval: 16
            repeat: true
            running: true
            onTriggered: {
                const panel = menu.children[0];
                const list = panel.children[0].children[0];
                if (test.step === 0) {
                    if (!Theme.Prefs.loaded)
                        return;
                    Theme.Prefs.motion = "expressive";
                    Theme.Prefs.motionSpeed = 1;
                    Theme.Prefs.bounce = 1;
                    menu.openFor(anchor, test.actions, Qt.point(15, 10));
                    dashboardSpring.start();
                    test.check(menu.opened && menu.activeFocus, "menu takes focus immediately");
                    test.check(menu.children.length === 1, "the canvas is the only visual; no extra dot");
                    test.check(panel.opacity === 0 && Math.abs(Math.max(panel.width, panel.height) * panel.scale - 10) < 0.01,
                               "the actual canvas starts at dot size");
                } else if (test.step <= 38) {
                    list.forceLayout();
                    const first = list.itemAtIndex(0);
                    const penultimate = list.itemAtIndex(5);
                    const last = list.itemAtIndex(6);
                    const span = panel.mapToItem(menu, panel.width, 0).x - panel.mapToItem(menu, 0, 0).x;
                    test.peakWidth = Math.max(span, test.peakWidth);
                    if (dashboardSpring.running && test.dashboardProgress > 0.1) {
                        const initialScale = 10 / Math.max(panel.width, panel.height);
                        const expectedScale = initialScale + (1 - initialScale) * test.dashboardProgress;
                        const expectedOpacity = Math.min(1, test.dashboardProgress * 1.6);
                        test.check(Math.abs(panel.scale - expectedScale) < 0.003 && Math.abs(panel.opacity - expectedOpacity) < 0.003,
                                   "canvas follows the dashboard spring and fade throughout playback");
                        ++test.springSamples;
                    }
                    if (first && penultimate && last) {
                        const icon = first.children[1];
                        const hint = first.children[2];
                        const label = first.children[3];
                        test.staggerSeen = test.staggerSeen || penultimate.children[1].opacity > last.children[1].opacity + 0.12;
                        test.leftToRightSeen = test.leftToRightSeen || (icon.opacity > label.opacity && label.opacity > hint.opacity);
                        if (!test.earlyPointerChecked && panel.opacity > 0.95 && icon.opacity > 0 && hint.opacity < 0.45) {
                            test.earlyPointerChecked = true;
                            test.check(first.children[0].enabled, "a visible row accepts pointer input before the shortcut has faded in");
                        }
                    }
                } else if (test.step === 39) {
                    test.check(test.springSamples >= 8, "sampled the dashboard curve across the opening");
                    test.check(test.peakWidth > menu.width + 1, "expressive entrance overshoots before settling");
                    test.check(test.staggerSeen, "the last two rows of a long menu do not enter together");
                    test.check(test.leftToRightSeen, "icon, label and shortcut appear from left to right");
                    test.check(test.earlyPointerChecked, "observed a visible row during the reveal");
                    test.check(panel.opacity === 1 && Math.abs(panel.mapToItem(menu, panel.width, 0).x - menu.width) < 0.01,
                               "panel settles at the original geometry");
                    menu.trigger(test.actions[0]);
                    test.check(test.invoked === 1 && !menu.visible, "action invokes once and closes immediately");
                    Theme.Prefs.motion = "standard";
                    test.peakWidth = 0;
                    menu.openFor(anchor, test.actions, null);
                    test.check(panel.opacity < 0.1, "reopening resets the animation");
                } else if (test.step <= 77) {
                    test.peakWidth = Math.max(test.peakWidth, panel.mapToItem(menu, panel.width, 0).x - panel.mapToItem(menu, 0, 0).x);
                } else {
                    test.check(test.peakWidth <= menu.width + 0.01, "standard motion does not overshoot");
                    menu.close();
                    console.log(test.failed ? "MENU_MOTION_FAILED" : "MENU_MOTION_PASSED");
                    Qt.exit(test.failed ? 1 : 0);
                    stop();
                }
                ++test.step;
            }
        }
    }
}
