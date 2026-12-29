// Run in an isolated shell tree with qs -n -p <tree>/mixer-test.qml.
// Set AETHER_MIXER_TEST_APP to the process stem to require its playback session.
// The test opens both pickers without writing any device or volume settings.
pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Caelestia.I18n
import qs.components
import qs.modules.bar.popouts as Popouts
import qs.modules.nexus as Nexus
import qs.modules.nexus.pages as Pages
import qs.services
import qs.utils

ShellRoot {
    id: test

    readonly property string requiredApp: Quickshell.env("AETHER_MIXER_TEST_APP") || ""
    readonly property var streams: Audio.streams.filter(n => n?.isSink && n.ready && n.audio)
    readonly property bool ready: !!Audio.sink?.ready && (!requiredApp || streams.some(n => n.name === requiredApp))

    function findAll(item: Item, match: var): var {
        const result = match(item) ? [item] : [];
        for (const child of item.children)
            result.push(...findAll(child, match));
        return result;
    }

    // There's no render loop to polish layouts in the hidden test window.
    function polish(item: Item): void {
        for (const child of item.children)
            polish(child);
        item.ensurePolished();
    }

    function check(page: Item, list: Item, settings: bool): string {
        if (!ready)
            return "lost the output or required playback session";
        const empty = findAll(page, item => item.visible && item.text === Tr.tr("No apps playing audio"));
        if (empty.length !== (streams.length ? 0 : 1))
            return "wrong mixer empty state";
        const devices = settings && Audio.source?.ready ? [Audio.sink, Audio.source] : [Audio.sink];
        const sliders = findAll(page, item => item.visible && item.interaction !== undefined);
        if (sliders.length !== streams.length + devices.length)
            return `expected ${devices.length} device and ${streams.length} application sliders, got ${sliders.length}`;
        const links = findAll(page, item => item.visible && item.inputDevice !== undefined && item.clicked !== undefined);
        for (const input of [false, true]) {
            const current = input ? Audio.source : Audio.sink;
            const link = links.find(item => item.inputDevice === input);
            if (!link || link.width <= 0 || link.height <= 0 || current && link.text !== (current.description || current.name))
                return `missing current ${input ? "input" : "output"} device shortcut`;
        }
        if (!list || list.height <= 0 || (!settings && list.height > list.contentHeight + 1))
            return "no visible application area";
        const apps = [];
        for (const node of [...devices, ...streams]) {
            const rows = findAll(page, item => item.visible && item.modelData === node && item.level !== undefined);
            if (rows.length !== 1)
                return `expected one visible row per playback node (${node.id})`;
            const row = rows[0];
            if (node.isStream) {
                const y = row.parent.mapToItem(list.contentItem, row.x, row.y).y;
                if (y < 0 || y + row.height > list.contentHeight + 1 || !row.label)
                    return `unreachable row (${node.id}, y=${y}, height=${row.height}, content=${list.contentHeight}, scale=${row.scale})`;
                if (!findAll(row, item => item.visible && (item instanceof Logo || (item.source && item.status !== undefined))).length)
                    return `missing application icon (${node.id})`;
                apps.push({ y, bottom: y + row.height, label: row.label, name: node.name });
            }
            const slider = findAll(row, item => item.interaction !== undefined)[0];
            if (!slider || Math.abs(slider.value - node.audio.volume) > 0.001 || slider.width < 100)
                return `wrong slider level or geometry (${node.id})`;
            if (!findAll(row, item => item.text === Strings.percentOne(node.audio.volume)).length)
                return `missing percentage (${node.id})`;
            const muteIcon = node.isSink ? Icons.getVolumeIcon(node.audio.volume, node.audio.muted) : Icons.getMicVolumeIcon(node.audio.volume, node.audio.muted);
            if (!findAll(row, item => item.icon === muteIcon && item.clicked !== undefined).length)
                return `missing mute action (${node.id})`;
        }
        apps.sort((a, b) => a.y - b.y);
        for (let i = 1; i < apps.length; i++) {
            const a = apps[i - 1], b = apps[i];
            if (a.bottom > b.y || (a.name === b.name && a.label === b.label))
                return `overlapping or indistinguishable rows (${i})`;
        }
        return "";
    }

    function checkPicker(page: Item, expected: int): string {
        if (page.nState.audioPicker !== expected)
            return "wrong audio shortcut destination";
        const lists = findAll(page, item => item.visible && item.nodes !== undefined && item.currentId !== undefined);
        if (expected === Nexus.NexusState.NoPicker)
            return lists.length ? "unexpected open picker" : "";
        const input = expected === Nexus.NexusState.InputPicker;
        const current = input ? Audio.source : Audio.sink;
        const devices = input ? Audio.sources : Audio.sinks;
        if (lists.length !== 1 || lists[0].currentId !== (current?.id ?? -1))
            return "wrong current device";
        const rows = findAll(lists[0], item => item.modelData && item.active !== undefined && item.index !== undefined);
        if (rows.length !== devices.length || !devices.every(node => rows.some(row => row.modelData === node && row.active === (node === current))))
            return "missing or incorrectly checked device";
        return "";
    }

    Window {
        id: window
        visible: false
        width: 1200
        height: Math.max(1200, Quickshell.screens[0].height)

        Item {
            id: panel
            width: window.width
            height: window.height

            Popouts.ClipWrapper {
                id: frame
                screen: Quickshell.screens[0]
                borderThickness: 4
            }
        }
    }

    Timer {
        readonly property list<int> destinations: [Nexus.NexusState.NoPicker, Nexus.NexusState.OutputPicker, Nexus.NexusState.InputPicker]
        property int index: 0
        property string phase: "open"
        property int ticks: 0

        function finish(error: string): void {
            stop();
            console.log(error ? `MIXER_FAIL ${phase} ${index}: ${error}` : "MIXER_PASSED");
            Qt.exit(error ? 1 : 0);
        }

        interval: 80
        repeat: true
        running: true
        onTriggered: {
            if (++ticks > 180)
                return finish("timed out waiting for the panel, output or required playback session");
            test.polish(panel);
            const popup = frame.content;
            const expected = destinations[index];
            if (phase === "open") {
                if (!test.ready || popup.nexus.active || popup.content.active || frame.width > 0.5)
                    return;
                popup.currentCenter = panel.height - 120;
                popup.currentName = "audio";
                popup.hasCurrent = true;
                phase = "flyout";
                return;
            }
            if (frame.offsetScale !== 0 || Math.abs(frame.width - popup.nonAnimWidth) > 0.1)
                return;
            if (phase === "flyout") {
                const mixer = popup.current;
                if (!mixer || popup.content.opacity < 1)
                    return;
                const list = test.findAll(mixer, item => item.flickableDirection !== undefined)[0];
                const error = test.check(mixer, list, false);
                if (error)
                    return finish(error);
                const settings = expected === Nexus.NexusState.NoPicker;
                const input = expected === Nexus.NexusState.InputPicker;
                const link = test.findAll(mixer, item => item.visible && item.clicked !== undefined && (settings ? item.icon === "settings" : item.inputDevice === input))[0];
                if (!link)
                    return finish("missing settings link");
                if (settings)
                    link.clicked();
                else
                    link.clicked(null);
                phase = "settings";
                return;
            }
            if (!popup.nexus.item || popup.nexus.opacity < 1 || Math.abs(frame.x - (panel.width - frame.width) / 2) > 0.5)
                return;
            if (frame.x < 0 || frame.width > panel.width || frame.height > panel.height)
                return finish(`settings at x=${frame.x}, ${frame.width}x${frame.height} outside ${panel.width}x${panel.height}`);
            const page = test.findAll(popup.nexus.item, item => item.visible && item instanceof Pages.AudioPage)[0];
            if (!page)
                return finish("did not land on Audio");
            const error = test.check(page, page.flickable, true) || test.checkPicker(page, expected);
            if (error)
                return finish(error);
            if (phase === "settings" && expected !== Nexus.NexusState.NoPicker) {
                const link = test.findAll(page, item => item.visible && item.inputDevice !== undefined && item.expanded && item.clicked !== undefined)[0];
                if (!link)
                    return finish("missing expanded device shortcut");
                link.clicked(null);
                if (page.nState.audioPicker !== Nexus.NexusState.NoPicker)
                    return finish("could not collapse the picker");
                // Reopen during the exit fade, before the same Nexus instance unloads.
                popup.close();
                popup.detach("audio", expected);
                phase = "reopen";
                return;
            }
            console.log("checked picker", expected, "playback rows", test.streams.length);
            popup.close();
            if (++index === destinations.length)
                return finish("");
            phase = "open";
        }
    }
}
