pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Windows as Win
import Caelestia
import Caelestia.Config
import Caelestia.Services
import qs.services
import qs.utils
import qs.modules.launcher.services

QtObject {
    id: root

    required property var openApp
    required property var closeLauncher

    function choice(label, icon, key, invoke) {
        let shortcut = "";
        if (key === Qt.Key_Return)
            shortcut = "Enter";
        else if (key === Qt.Key_Enter)
            shortcut = "Ctrl+Shift+Enter";
        else if (key === Qt.Key_Delete)
            shortcut = "Ctrl+Shift+Delete";
        else if (key)
            shortcut = "Ctrl+Shift+" + String.fromCharCode(key);
        return { label, icon, key, shortcut, invoke };
    }

    function filePath(value) {
        const path = String(value ?? "").replace(/\//g, "\\");
        if (!/^(?:[a-z]:\\|\\\\)/i.test(path) || Win.FsUtils.classify(path) !== "file")
            return "";
        return path;
    }

    function folderFor(path) {
        const split = path.lastIndexOf("\\");
        return split === 2 ? path.slice(0, 3) : path.slice(0, split);
    }

    function fileActions(rows, path, openLocation, copyLabel) {
        const directory = folderFor(path);
        rows.push(choice(copyLabel, "content_copy", Qt.Key_C, () => Win.Clipboard.copyText(path)));
        rows.push(choice("Open file location", "folder_open", Qt.Key_E, () => {
            root.closeLauncher();
            if (openLocation)
                openLocation();
            else
                Quickshell.execDetached(["explorer.exe", directory]);
        }));
        rows.push(choice("Open folder in Terminal", "terminal", Qt.Key_R, () => {
            root.closeLauncher();
            Quickshell.execDetached(["wt.exe", "-d", directory]);
        }));
    }

    function appActions(entry, activate, runNormally) {
        const temporary = Apps.usesTemporaryWorkspace(entry);
        const rows = [choice(temporary ? "Run in temporary workspace" : "Use opening default", "play_arrow", Qt.Key_Return, activate)];
        const id = entry.id;
        rows.push(choice("Open", "play_arrow", 0, () => runNormally(entry)));
        if (!entry.runInTerminal)
            rows.push(choice("Open here", "open_in_new", 0, () => root.openApp(entry, "here")));
        if (!entry.runInTerminal)
            rows.push(choice("Go to existing", "switch_access_shortcut", 0, () => root.openApp(entry, "visit")));
        if (!entry.runInTerminal || temporary)
            rows.push(choice("Run normally", "play_arrow", 0, () => runNormally(entry)));
        if (id && (temporary || (!entry.runInTerminal && Win.AppActions.temporaryWorkspaceCandidate(id)))) {
            rows.push(choice(temporary ? "Turn off temporary workspace" : "Prefer temporary workspace",
                             "open_in_new", 0, () => {
                const current = Array.from(GlobalConfig.launcher.temporaryWorkspaceApps);
                GlobalConfig.launcher.temporaryWorkspaceApps = temporary ? current.filter(value => value !== id)
                    : current.includes(id) ? current : [...current, id];
            }));
        }
        const info = Win.AppActions.info(id);
        const terminal = String(info.packageFamilyName ?? "").toLowerCase() === "microsoft.windowsterminal_8wekyb3d8bbwe";
        if (info.canRunAsAdmin || terminal) {
            rows.push(choice("Run as administrator", "admin_panel_settings", Qt.Key_Enter, () => {
                root.closeLauncher();
                if (info.canRunAsAdmin)
                    Win.AppActions.runAsAdmin(id);
                else
                    Quickshell.execDetached(["powershell.exe", "-NoProfile", "-NonInteractive",
                        "-WindowStyle", "Hidden", "-Command", "Start-Process wt.exe -Verb RunAs"]);
            }));
        }

        const terminalPath = terminal ? Quickshell.env("LOCALAPPDATA") + "\\Microsoft\\WindowsApps\\wt.exe" : "";
        const path = filePath(entry.comment) || filePath(terminalPath);
        if (path) {
            fileActions(rows, path, info.canOpenLocation ? () => Win.AppActions.openFileLocation(id) : null,
                        path.toLowerCase().endsWith(".lnk") ? "Copy shortcut path" : "Copy path");
        } else if (id) {
            rows.push(choice("Copy app ID", "content_copy", Qt.Key_C, () => Win.Clipboard.copyText(id)));
            if (info.canOpenLocation) {
                rows.push(choice("Open file location", "folder_open", Qt.Key_E, () => {
                    root.closeLauncher();
                    Win.AppActions.openFileLocation(id);
                }));
            }
        }

        const favorites = Array.from(GlobalConfig.launcher.favouriteApps);
        const favorite = favorites.includes(id);
        if (id && (favorite || !Strings.testRegexList(favorites, id))) {
            rows.push(choice(favorite ? "Remove from favorites" : "Add to favorites",
                             favorite ? "keep_off" : "keep", 0, () => {
                const current = Array.from(GlobalConfig.launcher.favouriteApps);
                GlobalConfig.launcher.favouriteApps = favorite ? current.filter(value => value !== id)
                    : current.includes(id) ? current : [...current, id];
            }));
        }
        if (info.packaged) {
            rows.push(choice("App settings", "info", 0, () => {
                root.closeLauncher();
                Win.AppActions.openAppSettings(id);
            }));
        }
        if (info.canUninstall) {
            rows.push(choice("Manage installation", "delete", Qt.Key_Delete, () => {
                root.closeLauncher();
                Win.AppActions.uninstall(id);
            }));
        }
        return rows;
    }

    function forItem(kind, item, activate, runNormally) {
        if (!item)
            return [];
        if (kind === "calc")
            return [choice("Copy result", "content_copy", Qt.Key_C, activate)];
        const entry = item.modelData;
        if (!entry)
            return [];
        if (kind === "apps")
            return appActions(entry, activate, runNormally);
        if (kind === "wallpaper") {
            const rows = [choice("Set wallpaper", "wallpaper", Qt.Key_Return, activate)];
            const path = filePath(entry.path);
            if (path)
                fileActions(rows, path, null, "Copy path");
            return rows;
        }

        const primary = kind === "actions" ? "Run command" : "Apply";
        const rows = [choice(primary, kind === "actions" ? "play_arrow" : "check", Qt.Key_Return, activate)];
        if (entry.name) {
            rows.push(choice("Copy name", "content_copy", Qt.Key_C,
                             () => Win.Clipboard.copyText(String(entry.name))));
        }
        return rows;
    }

    function shortcutEvent(event) {
        const modifiers = event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.AltModifier | Qt.MetaModifier);
        if (modifiers !== (Qt.ControlModifier | Qt.ShiftModifier))
            return 0;
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
            return Qt.Key_Enter;
        return [Qt.Key_C, Qt.Key_E, Qt.Key_R, Qt.Key_Delete].includes(event.key) ? event.key : 0;
    }
}
