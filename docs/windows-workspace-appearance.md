# Workspace appearance (Windows, opt-in)

Use Caelestia for **Wallpaper** and **Launcher** in Mix & Match, and **Aether** for **Bar**. Enable the Caelestia wallpaper on your intended displays and run AetherWM in Hyprland mode. This needs the matching AetherWM, Windows Quickshell, and shell from this revision. Older engines or AetherWM builds silently keep inherited appearance.

1. In Aether Settings, open **Wallpaper → Workspace appearance → Open Aether settings folder**. Create `workspace-appearance.json` next to `windows.json` (`%USERPROFILE%\.config\caelestia` by default, or `%XDG_CONFIG_HOME%\caelestia`). Save UTF‑8 JSON. The first time you create the file, reload the shell if it does not pick up the new file.
2. Edit both image paths in the example to existing local stills. `wallpaper` and `palette` may refer to different profiles; `"inherit"` keeps that field's existing appearance. A palette is one fixed accent, not a system theme. It never samples or exports your wallpaper.
3. For per-display rules, run the installed `hyprctl.exe -j monitors` in the running Aether environment; read `aetherAppearance.deviceId` on the intended row. This is the Windows monitor device/instance identity, not `id`, `name`, or a model name. Treat it as machine-local; leaving an identity out uses the default rules. A cable/adapter change can change the PnP instance; look it up again instead of matching by position.

```json
{
  "version": 1,
  "enabled": true,
  "profiles": {
    "grove": {"image": "C:/Users/you/Pictures/grove.png", "accent": "#dcefb8"},
    "dusk": {"image": "C:/Users/you/Pictures/dusk.jpg", "accent": "#563752"}
  },
  "defaults": {"wallpaper": "inherit", "palette": "inherit"},
  "groups": {
    "1-3": {"wallpaper": "grove", "palette": "grove"},
    "4-5": {"wallpaper": "dusk", "palette": "dusk"}
  },
  "displays": {
    "ABC1234-5&123456&0&UID7": {
      "groups": {
        "1-3": {"wallpaper": "inherit", "palette": "inherit"},
        "4-5": {"wallpaper": "inherit", "palette": "inherit"}
      }
    }
  },
  "reduceMotion": false
}
```

Only `1-3` and `4-5` are group selectors. Other normal slots use defaults. Each field resolves in order: global default → display default → global group → display group. For a trial affecting **just one display**, put the two non-inherited group rules under that display in `displays` instead of under the top-level `groups`. The file accepts one or two profiles with absolute drive-letter PNG/JPEG/WebP paths and an optional opaque `#RRGGBB` accent. Set `enabled` to `false` or remove the file to opt out. `reduceMotion: true`, disabled Windows animation effects, or Aether animation scale zero skips the appearance fade.

The scope is the existing Caelestia wallpaper and exactly two chrome roles: the Aether bar’s active workspace pill, and the Caelestia launcher search badge. The ink on those accents is picked for contrast. Launcher typing and focus, wallpaper clock and visualizer, glass/reflections, other shell skins, video, and global wallpaper and palette settings retain their existing paths. Wallpaper Engine still takes precedence when configured. The old `WorkspaceWallpapers` user mod calls the global wallpaper setter: leave it disabled during this trial.

Moving within a group does not restart the appearance transition. The current wallpaper and accent stay in place while the requested still loads or fails. If you repair a missing file, leave and re-enter its group to retry. Reversing during a fade starts from the current blend; a third choice waits for one image to retire. The local renderer supports up to four screens and keeps at most two wallpaper endpoints per eligible display, with decoded stills capped at 1920 pixels on either axis independently of the cover crop. On high-density screens a plain filename can decode smaller to leave room for Qt's automatic density variants; an explicit `@1x` filename selects its own file at density 1. The cap is an output-dimension limit, not a peak decoding, texture residency or presentation-time measurement. The transition waits for usable Qt image geometry and `Image.Ready`; first texture upload and first displayed frame are separate native checks. No screen-size snapshot is added to a profile fade.

A temporary missing WM reply retries on the event connection without claiming a new display assignment. Ambiguous, mirrored, detached, or otherwise unverified outputs drop scoped decoration and use the inherited renderer. Opting out on the same verified display instead lets the inherited renderer prepare; if its global media is still unavailable after 1.5 seconds, the shell's ordinary surface color is available as a fallback. No wallpaper or palette setting is written by these transitions.

## Short Windows trial

Use two displays with one inherited peer. Read direct `hyprctl.exe -j monitors` and reconcile the intended device identity and its positive `aetherAppearance.slot`. On the target display switch **1 → 4 → 5 → 1**, then rapidly **4 → 1** once. The still, active pill and open launcher badge should change together only on the target; the **4 → 5** workspace navigation should not replay the appearance fade. Keep typing in an already open launcher, verify desktop clock/visualizer still work, and repeat with a missing scoped still and Windows animation effects off. Try cold opt-out with a healthy global still, a healthy global video, and broken global media. Include mixed scaling or orientation and unplug/replug where available. Native display attachment, pipe behavior, media readiness, WorkerW layering and Windows timing require separate signed-in evidence; headless Qt results do not establish them.
