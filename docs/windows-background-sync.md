# Windows backgrounds in Aether

Open **Aether Settings → Wallpaper → Windows backgrounds**. These controls set what Windows shows without Aether running; they do not capture apps, animation, or widgets.

## Windows desktop

**Match the Windows desktop** is off by default. Turn it on, then press **Sync now** to apply the saved Aether wallpaper. A later wallpaper choice in Aether can update the Windows desktop after its save completes. Previews, startup, and changes merely observed on disk or mirrored from Ryogami do not publish automatically. Turning sync off leaves the last Windows desktop pictures in place.

Choose a different still for any physical display. Unassigned displays follow Aether’s shared wallpaper. If the shared wallpaper is a video, choose a still for each display. Per-display pictures require one **native Windows virtual desktop**; AetherWM workspaces do not count toward that limit.

For multiple native Windows desktops, use [Windows Settings → Personalization → Background](https://support.microsoft.com/en-us/windows/experience/personalization/change-the-desktop-background-in-windows). Select **Picture**, add the still if needed, then right-click it under **Recent images** and choose **Set for all desktops**. This sets a shared Windows picture, not per-monitor overrides. Aether does not automatically apply per-display stills across native virtual desktops.

## Windows lock screen

Set Windows **Settings → Personalization → Lock screen** to **Picture**, then select **Set Windows lock screen** in Aether. It uses the saved shared Aether still at the time you click, not a preview, monitor override, or unsaved fallback. Save a still in Aether first if the shared wallpaper is blank or a video. Desktop sync does not need to be on. Workspace switches and later wallpaper changes leave the Windows lock screen unchanged; select the action again to replace it.

Aether requires Spotlight and Slideshow to be explicitly off, as [observed when Picture is selected in Windows 11 Settings](https://www.elevenforum.com/t/change-lock-screen-background-to-spotlight-picture-or-slideshow-in-windows-11.911/). Missing, inaccessible, malformed, or conflicting mode values are not treated as Picture. Aether does not switch modes, change sign-in settings, or alter the separate Aether lock overlay.

Desktop preferences are stored in `windows.json` as `syncWindowsDesktop` and `windowsDesktopStills`. The still map is keyed by Windows monitor device path; `qs ipc call wallpaper windowsDisplays` prints the active monitor identities. The engine caches applied stills locally so Windows can reopen them without the original source volume.

## Verification

Host checks (no Windows settings writes):

```sh
node --test tests/windows-background-sync/*.test.mjs
python3 tests/windows-background-sync/cli-host.py
python3 tests/windows-background-sync/lock-host.py
```

These exercise the QML callbacks with controlled process/file/native boundaries, the CLI commit against disposable files, and the C++ lock-mode and setter boundaries with fixtures. They do not qualify the mounted Windows shell or actual Windows background effects.

On an isolated Windows test profile, use distinct shared, preview, and per-display images. With desktop sync off, set the lock screen once in Picture mode and inspect it with Win+L. Switch workspaces and save another wallpaper; verify the lock still is unchanged. Check that blank/video wallpaper and Spotlight/Slideshow do not replace it. Separately enable desktop sync and verify per-display assignment with one native virtual desktop, refusal with two, and that the lock still is unchanged. The final Picture read is immediately before the setter, not an atomic transaction with Windows Settings.
