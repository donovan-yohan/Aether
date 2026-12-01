# Match Windows backgrounds to Aether

Open **Aether Settings → Wallpaper → Windows backgrounds**. Desktop and lock-screen sync are separate opt-ins and default to off. Turn on a target or press **Sync now** to publish the currently saved wallpaper. Later wallpaper choices update Windows after Aether commits them; previews, shell startup and live animation do not publish anything.

Windows shows the saved pictures without Aether running. Choose a different still for each physical display if it has its own art. Unassigned displays follow Aether's shared picture. If the shared wallpaper is a video, select a still for every display and the lock screen you sync. This feature does not capture apps or widgets. Per-display pictures require a single **native Windows virtual desktop**. AetherWM workspaces are separate and don't count against this limit.

The native Windows lock screen uses one still. Set Windows **Settings → Personalization → Lock screen** to **Picture** first. Aether won't change Spotlight or Slideshow mode, Windows sign-in settings, or the separate Aether lock overlay. The lock-screen still can follow the wallpaper or be selected separately.

The settings are stored in `windows.json` as `syncWindowsDesktop`, `syncWindowsLockScreen`, `windowsDesktopStills` (a map keyed by Windows monitor device path), and `windowsLockStill`. `qs ipc call wallpaper windowsDisplays` prints the active monitor identities for local setup. Keep machine-specific IDs and image paths out of shared defaults. The engine keeps the published images in a local AetherShell data folder so Windows doesn't depend on a removable source volume.

Turning sync off leaves the last pictures in Windows. To change them afterward, use normal Windows Personalization. There is no service, new sign-in task, restart, or animation capture involved in this feature.

## Verification

Run `node --test tests/windows-background-sync/sync.test.mjs` to exercise the commit and target policy. On a Windows test profile, set both targets to distinct images, pick two distinct per-display stills, and close Aether. Read back the OS desktop assignments and use Win+L to inspect the Windows lock screen. Relaunch Aether and verify the live desktop takes over. Repeat with both switches off, Spotlight selected, and two native virtual desktops to check that their existing backgrounds are not replaced by the incompatible route.
