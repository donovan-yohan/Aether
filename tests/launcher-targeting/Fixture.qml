import QtQuick
import QtQuick.Window
import Quickshell
import Quickshell.Windows
import qs.services

Window {
    id: root
    visible: true
    property string bindingsJson
    readonly property var bindings: bindingsJson ? JSON.parse(bindingsJson) : null
    readonly property var binding: bindings?.launcher
    property list<Drawer> views

    Shortcuts {}

    property ShellScreen occupied: ShellScreen { name: "primary"; monitor: { return { fullscreen: true }; } }
    property ShellScreen emptyLeft: ShellScreen { name: "left"; monitor: { return { fullscreen: false }; } }
    property ShellScreen emptyBelow: ShellScreen { name: "below"; monitor: { return { fullscreen: false }; } }
    property ShellScreen fullscreen: ShellScreen { name: "right"; monitor: { return { fullscreen: true }; } }
    property ShellScreen retired: ShellScreen { name: "left"; monitor: { return { fullscreen: false }; } }

    Component.onCompleted: {
        Screens.screens = [occupied, emptyLeft, emptyBelow, fullscreen];
        Hypr.focusedMonitor = occupied.monitor;
        views = [primaryView, leftView, belowView, rightView];
    }

    Drawer { id: primaryView; targetScreen: root.occupied }
    Drawer { id: leftView; targetScreen: root.emptyLeft }
    Drawer { id: belowView; targetScreen: root.emptyBelow }
    Drawer { id: rightView; targetScreen: root.fullscreen }

    function mark(screen, legacyName) {
        Input.cursor = screen;
        Input.legacyName = legacyName;
    }

    function isOpen(expected) {
        return views.map(v => v.visible ? '1' : '0').join('') === expected;
    }

    function runCases() {
        const failures = [];
        function check(ok, name) {
            if (!ok)
                failures.push(name + ' [visible=' + views.map(v => v.visible ? '1' : '0').join('') + ', samples=' + Input.samples + ', bound=' + views.map(v => v.screenState?.launcher).join(',') + ']');
        }

        mark(emptyLeft, emptyLeft.name);
        check(isOpen('0000') && Input.samples === 0, 'hover alone does nothing');
        const win = Hotkeys.globalShortcut(binding);
        win.pressed();
        check(isOpen('0000') && Input.samples === 0, 'press does not route before release');
        win.released();
        check(isOpen('0100') && Input.samples === 1, 'Win tap opens left with fullscreen foreground elsewhere');
        check(Input.cursor === emptyLeft && Hypr.focusedMonitor === occupied.monitor,
              'opening over an empty desktop does not change pointer or WM monitor');
        check(Hotkeys.drawers.isOpen('launcher') === '1', 'IPC reads the open left launcher, not stale focus');
        mark(emptyBelow, emptyBelow.name);
        Hotkeys.tap(binding);
        check(isOpen('0000'), 'Win closes the open launcher after moving to a different display');
        check(Input.cursor === emptyBelow && Hypr.focusedMonitor === occupied.monitor,
              'closing an existing launcher does not alter the new pointer or WM target');

        mark(emptyBelow, emptyLeft.name);
        Hotkeys.drawers.toggle('launcher');
        check(isOpen('0010'), 'IPC opens by screen identity, not an ambiguous screen label');
        Hotkeys.drawers.toggle('launcher');
        check(isOpen('0000'), 'IPC closes its open launcher');

        const beforePicker = Input.samples;
        ShellState.openLauncherWith('>wallpaper ');
        check(isOpen('0010') && ShellState.launcherQueryScreen === emptyBelow && Input.samples === beforePicker + 1,
              'the wallpaper query and drawer share one cursor target');
        ShellState.launcherQuery = '';
        Hotkeys.drawers.toggle('launcher');
        check(isOpen('0000'), 'launcher picker closes in place');

        mark(fullscreen, fullscreen.name);
        Hotkeys.tap(binding);
        check(isOpen('0000'), 'fullscreen on the selected monitor blocks opening');

        mark(retired, retired.name);
        ShellState.openLauncherWith('>scheme ');
        check(isOpen('0000') && !ShellState.launcherQuery, 'a retired picker target cannot leave a query behind');
        Hotkeys.tap(binding);
        check(isOpen('0000'), 'retired/unmounted cursor screen cannot select another display by name');
        if (!isOpen('0000'))
            Hotkeys.drawers.toggle('launcher');

        Hypr.focusedMonitor = emptyBelow.monitor;
        mark(null, '');
        Hotkeys.tap(binding);
        check(isOpen('0010'), 'failed cursor lookup falls back to the focused display');
        Hotkeys.drawers.toggle('launcher');

        WinSettings.distroMode = true;
        mark(emptyLeft, emptyLeft.name);
        Hotkeys.tap(binding);
        check(isOpen('0000') && WinSettings.command === 'overview', 'distro mode keeps its own launcher');
        WinSettings.distroMode = false;

        Hotkeys.globalShortcut(bindings.dashboard).pressed();
        check(ShellState.forScreen(emptyBelow).dashboard && !ShellState.forScreen(emptyLeft).dashboard,
              'ordinary dashboard shortcut still uses actual WM focus');
        check(Hypr.focusedMonitor === emptyBelow.monitor, 'targeting never changes WM focus');

        return failures.length ? 'FAIL ' + failures.join('; ') : 'PASS launcher targeting';
    }
}
