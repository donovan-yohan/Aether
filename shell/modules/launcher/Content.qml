pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Windows as Win
import Caelestia
import Caelestia.Config
import Caelestia.I18n
import qs.components
import qs.components.controls
import qs.services
import qs.modules.launcher.services
import qs.modules.aetherbar

Item {
    id: root

    required property ScreenState screenState
    required property ShellScreen screen
    required property var panels
    required property real maxHeight

    readonly property int padding: Tokens.padding.large
    readonly property int rounding: Tokens.rounding.extraLarge
    readonly property string resultKind: list.showWallpapers ? "wallpaper" : list.currentList?.displayState ?? "apps"

    implicitWidth: listWrapper.width + padding * 2
    implicitHeight: search.height + Math.max(listWrapper.height, resultMenu.opened ? resultMenu.implicitHeight + padding : 0)
                    + padding + search.anchors.bottomMargin

    // Keep the invoking surface alive until the WM has captured and consumed its route.
    property string openPending: ""

    function openApp(entry, mode): void {
        if (openPending || !screenState.launcher)
            return;
        const cfg = GlobalConfig.launcher;
        if (Win.AppActions.openLauncherApp(entry.id, screen, root.Window.window, mode, cfg.closedAction,
                                           cfg.multiWindowAction, cfg.singleInstanceAction))
            openPending = entry.id;
        else
            Apps.openNotice("unavailable", mode === "here");
    }

    Connections {
        target: Win.AppActions
        function onLauncherOpenFinished(id, result, here): void {
            if (root.openPending !== id)
                return;
            root.openPending = "";
            if (result === "launched" || result === "visited" || result === "started")
                root.screenState.launcher = false;
            else if (result !== "unconfirmed")
                Apps.openNotice(result, here);
        }
    }

    function cancelOpen(): void {
        if (openPending) {
            Win.AppActions.cancelLauncherOpen(openPending);
            openPending = "";
        }
    }
    Component.onDestruction: cancelOpen()

    function launchApp(entry: DesktopEntry, normally: bool): void {
        if (openPending || Win.AppActions.launcherBusy())
            return;
        if (!normally && Apps.usesTemporaryWorkspace(entry)) {
            const targetScreen = screen;
            screenState.launcher = false;
            Apps.launch(entry, targetScreen, false);
        } else if (!normally && !entry.runInTerminal) {
            openApp(entry, "default");
        } else {
            Apps.launch(entry, screen, normally);
            screenState.launcher = false;
        }
    }

    function activateResult(item): void {
        if (!item)
            return;
        if (list.showWallpapers) {
            if (Colours.scheme === "dynamic" && item.modelData.path !== Wallpapers.actualCurrent)
                Wallpapers.previewColourLock = true;
            Wallpapers.setWallpaper(item.modelData.path);
            screenState.launcher = false;
        } else if (resultKind === "calc") {
            item.onClicked();
        } else if (resultKind === "apps") {
            launchApp(item.modelData, false);
        } else {
            item.modelData.onClicked(list.currentList);
        }
    }

    function resultActions(item): var {
        return actions.forItem(resultKind, item, () => root.activateResult(item), entry => root.launchApp(entry, true));
    }

    function openResultMenu(item, position): void {
        const entries = resultActions(item);
        if (entries.length)
            resultMenu.openFor(item, entries, position);
    }

    function handleResultShortcut(event, menuEntries): bool {
        const key = actions.shortcutEvent(event);
        if (!key)
            return false;
        const entries = menuEntries ?? resultActions(list.currentList?.currentItem);
        const entry = entries.find(action => action.key === key);
        if (entry)
            resultMenu.trigger(entry);
        event.accepted = true;
        return true;
    }

    function handleSearchShortcut(event): bool {
        if (event.isAutoRepeat && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
            event.accepted = true;
            return true;
        }
        const modifiers = event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier | Qt.MetaModifier);
        if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && modifiers === Qt.ShiftModifier) {
            openResultMenu(list.currentList?.currentItem, null);
            event.accepted = true;
            return true;
        }
        return handleResultShortcut(event);
    }

    ResultActions {
        id: actions

        openApp: (entry, mode) => root.openApp(entry, mode)
        closeLauncher: () => root.screenState.launcher = false
    }

    Item {
        id: listWrapper

        implicitWidth: list.width
        implicitHeight: list.height + (list.idle ? 0 : root.padding)

        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: search.top
        anchors.bottomMargin: root.padding

        ContentList {
            id: list

            content: root
            screenState: root.screenState
            panels: root.panels
            maxHeight: root.maxHeight - search.implicitHeight - root.padding * 3
            search: search
            padding: root.padding
            rounding: root.rounding
            onContextRequested: (item, position) => root.openResultMenu(item, position)
        }
    }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton
        visible: resultMenu.opened
        z: 24
        onClicked: resultMenu.close()
    }

    ResultMenu {
        id: resultMenu

        availableHeight: root.maxHeight - search.height - root.padding * 3
        bottomEdge: search.y
        onDismissed: {
            if (root.screenState.launcher)
                search.forceActiveFocus(Qt.PopupFocusReason);
        }
        onShortcutPressed: event => root.handleResultShortcut(event, resultMenu.rows)
    }

    SearchBar {
        id: search

        objectName: "launcherSearch"
        workspaceAppearance: ShellState.componentsFor(root.screen)?.appearance ?? null

        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: root.padding
        anchors.bottomMargin: CUtils.clamp(root.padding - Config.border.thickness, 0, root.padding)

        topPadding: Math.round((Tokens.padding.medium + Tokens.padding.large) / 2)
        bottomPadding: Math.round((Tokens.padding.medium + Tokens.padding.large) / 2)

        placeholderText: Tr.tr("Type \"%1\" for commands").arg(GlobalConfig.launcher.actionPrefix)

        onAccepted: root.activateResult(list.currentList?.currentItem)
        onTextChanged: resultMenu.close()

        Keys.onUpPressed: list.currentList?.decrementCurrentIndex()
        Keys.onDownPressed: list.currentList?.incrementCurrentIndex()

        Keys.onEscapePressed: root.screenState.launcher = false

        Keys.priority: Keys.BeforeItem
        Keys.onPressed: event => {
            if (root.handleSearchShortcut(event))
                return;
            if (!GlobalConfig.launcher.vimKeybinds)
                return;

            if (event.modifiers & Qt.ControlModifier) {
                if (event.key === Qt.Key_J || event.key === Qt.Key_N) {
                    list.currentList?.incrementCurrentIndex();
                    event.accepted = true;
                } else if (event.key === Qt.Key_K || event.key === Qt.Key_P) {
                    list.currentList?.decrementCurrentIndex();
                    event.accepted = true;
                }
            } else if (event.key === Qt.Key_Tab) {
                list.currentList?.incrementCurrentIndex();
                event.accepted = true;
            } else if (event.key === Qt.Key_Backtab || (event.key === Qt.Key_Tab && (event.modifiers & Qt.ShiftModifier))) {
                list.currentList?.decrementCurrentIndex();
                event.accepted = true;
            }
        }

        function takeLauncherQuery(): void {
            if (!root.screenState.launcher || !ShellState.launcherQuery || ShellState.launcherQueryScreen !== root.screenState.modelData)
                return;
            search.text = ShellState.launcherQuery;
            ShellState.launcherQuery = "";
        }

        Component.onCompleted: forceActiveFocus()

        Connections {
            function onLauncherChanged(): void {
                if (root.screenState.launcher) {
                    // Reopening during the unload hold reuses this search field.
                    search.forceActiveFocus();
                } else {
                    root.cancelOpen();
                    resultMenu.close();
                    search.text = "";
                }
            }

            function onSessionChanged(): void {
                if (!root.screenState.session && root.screenState.launcher)
                    search.forceActiveFocus();
            }

            target: root.screenState
        }

        // Aether: Super+W can be routed to Caelestia's own wallpaper list (Settings > Home > Wallpaper picker)
        Connections {
            Component.onCompleted: search.takeLauncherQuery()

            function onLauncherQueryChanged(): void {
                search.takeLauncherQuery();
            }

            target: ShellState
        }

        // Aether: the wallpaper picker key (Super+W / `aether walls`) while the launcher is up hands over to
        // Aether's own picker (same wallpaper folder, Paths.wallsdir): the launcher shrinks back into the middle
        // of the screen as the picker grows out of it, so the one panel seems to morph into the other.
        Connections {
            function onPickerOpenChanged(): void {
                if (!AetherBarConfig.pickerOpen || !root.screenState.launcher)
                    return;
                root.screenState.launcher = false;
            }

            target: AetherBarConfig
        }
    }
}
