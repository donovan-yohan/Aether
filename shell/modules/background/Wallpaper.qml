pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Caelestia.Config
import qs.services

WorkspaceAppearance {
    id: wallpaper

    required property ShellScreen screen

    route: WorkspaceProfiles.route(screen)
    reducedMotion: WorkspaceProfiles.reducedMotion
    motionScale: Tokens.anim.durations.scale
    pixelRatio: screen?.devicePixelRatio ?? 1
    inheritedRenderer: LegacyWallpaper { shellScreen: wallpaper.screen }

    ShellState.ComponentRef {
        screen: wallpaper.screen
        slot: "appearance"
        component: wallpaper
    }
}
