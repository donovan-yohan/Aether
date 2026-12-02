pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Windows as Win
import Caelestia
import Caelestia.Config
import Caelestia.Models
import qs.utils

Searcher {
    id: root

    function usesTemporaryWorkspace(entry: DesktopEntry): bool {
        return !entry.runInTerminal && Array.from(GlobalConfig.launcher.temporaryWorkspaceApps).includes(entry.id);
    }

    function launch(entry: DesktopEntry, screen: ShellScreen, normally: bool): void {
        if (!normally && usesTemporaryWorkspace(entry)) {
            if (!Win.AppActions.launchInTemporaryWorkspace(entry.id, screen))
                temporaryWorkspaceNotice("unavailable");
            return;
        }
        appDb.incrementFrequency(entry.id);

        if (entry.runInTerminal)
            Quickshell.execDetached({
                command: [...GlobalConfig.general.apps.terminal, `${Quickshell.shellDir}/assets/wrap_term_launch.sh`, ...entry.command],
                workingDirectory: entry.workingDirectory
            });
        else
            entry.execute();
    }

    function openNotice(result: string, here: bool): void {
        const alternative = here ? " Choose Open to use your usual action." : " Choose Run normally for the app’s own launch behavior.";
        const message = result === "unconfirmed" ? "Windows may already have acted. Check the app before trying again."
            : result === "stay" ? "The app is already running. You’re still on this workspace."
            : result === "changed" ? "The launch location or foreground changed. Nothing else was requested." + (here ? alternative : "")
            : "A window could not be opened safely here." + alternative;
        Toaster.toast(here ? "Open here" : "Open", message, "open_in_new");
    }

    function temporaryWorkspaceNotice(result: string): void {
        const retry = "Use Run normally in the app’s actions.";
        const message = result === "already-running" ? "An app with this executable is already running. " + retry
            : result === "unsupported" ? "This app or shortcut does not support a tracked launch. " + retry
            : result === "changed" ? "The launch display or workspace changed. Try again from the intended display."
            : result === "failed" ? "Windows could not start the app. " + retry
            : result === "unconfirmed" ? "Aether could not confirm the app’s window. Check whether it opened before retrying."
            : "No temporary workspace is available for this launch. " + retry;
        Toaster.toast("Temporary workspace launch", message, "open_in_new");
    }

    Connections {
        target: Win.AppActions
        function onLauncherOpenFinished(entryId, result, here): void {
            if (["launched", "started", "visited"].includes(result))
                appDb.incrementFrequency(entryId);
            else if (result === "unconfirmed")
                root.openNotice(result, here);
        }
        function onTemporaryWorkspaceFinished(entryId, result): void {
            if (result === "launched")
                appDb.incrementFrequency(entryId);
            else
                root.temporaryWorkspaceNotice(result);
        }
    }

    function search(search: string): var {
        const prefix = GlobalConfig.launcher.specialPrefix;

        if (search.startsWith(`${prefix}i `)) {
            keys = ["id", "name"];
            weights = [0.9, 0.1];
        } else if (search.startsWith(`${prefix}c `)) {
            keys = ["categories", "name"];
            weights = [0.9, 0.1];
        } else if (search.startsWith(`${prefix}d `)) {
            keys = ["comment", "name"];
            weights = [0.9, 0.1];
        } else if (search.startsWith(`${prefix}e `)) {
            keys = ["execString", "name"];
            weights = [0.9, 0.1];
        } else if (search.startsWith(`${prefix}w `)) {
            keys = ["startupClass", "name"];
            weights = [0.9, 0.1];
        } else if (search.startsWith(`${prefix}g `)) {
            keys = ["genericName", "name"];
            weights = [0.9, 0.1];
        } else if (search.startsWith(`${prefix}k `)) {
            keys = ["keywords", "name"];
            weights = [0.9, 0.1];
        } else {
            keys = ["name"];
            weights = [1];

            if (!search.startsWith(`${prefix}t `))
                return query(search).map(e => e.entry);
        }

        const results = query(search.slice(prefix.length + 2)).map(e => e.entry);
        if (search.startsWith(`${prefix}t `))
            return results.filter(a => a.runInTerminal);
        return results;
    }

    function selector(item: var): string {
        return keys.map(k => item[k]).join(" ");
    }

    list: appDb.apps
    useFuzzy: GlobalConfig.launcher.useFuzzy.apps

    AppDb {
        id: appDb

        path: `${Paths.state}/apps.sqlite`
        favouriteApps: GlobalConfig.launcher.favouriteApps
        entries: DesktopEntries.applications.values.filter(a => !Strings.testRegexList(GlobalConfig.launcher.hiddenApps, a.id))
    }
}
