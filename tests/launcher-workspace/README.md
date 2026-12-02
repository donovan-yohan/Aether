# Temporary workspace launcher checks

For Open, Open here, Go to existing, the three Enter/click defaults, supported apps and additional test commands, see [OPEN.md](OPEN.md).

Run from the repository root with an existing private scratch directory:

```sh
node --test tests/launcher-workspace/launcher.test.mjs tests/launcher-workspace/crash-custody.test.mjs
rustc --edition=2024 --test tests/launcher-workspace/policy.rs -o "$TMPDIR/aether-launch-policy"
"$TMPDIR/aether-launch-policy"
node tests/launcher-workspace/prepared-child.mjs "$TMPDIR"
node tests/launcher-workspace/wm-custody.mjs "$TMPDIR"
python3 tests/launcher-workspace/reservation-host.py
python3 tests/launcher-workspace/reservation-host.py --retirement
```

The retirement check holds the WM lock after the real event loop receives the exact exit message, refuses quit, then verifies replay behind native input with a fresh route and foreground.

The Node tests execute shipping QML JavaScript bodies with recording DesktopEntry/Win.AppActions facades and verify native source call sites. The Rust policy probe runs lease policy and framing, including a Unix socket pair. The C++ and Rust custody probes compile the production creation and release/drop bodies against recording Win32 facades. The reservation probe runs production selection, monitor loading, workspace restore, and final-release admission with an injected palette error and intervening foreign workspace contents. The palette-failure controls separately destroy and replace one origin HWND after hide, while a distinct sampled stack head survives; only that survivor may be restored. The quit host additionally holds the real placement lane across a native-owner change and exercises matching/stale park custody and reveal ticket isolation. These are not Windows or mounted-QML tests.

In the composed WM, also run `python3 tests/desktop-reveal/run-host.py` and `python3 tests/modifier-drag/quit-host.py`. Reveal rejects a launcher-owned visible workspace, skips a launcher-owned empty target, and won't restore into a leased origin. The ordinary runner uses the current per-HWND implementation, not the historical private FIFO. Quit refuses new launcher admission and waits outside the WM lock for the already-granted creation fence or exact shell death; it doesn't wait for released apps. A slow custody wait is diagnosed without using its deadline as permission to exit.

## Headless Windows custody probe (not run by the source lane)

Use an existing private Windows scratch directory, a Developer PowerShell with MSVC, and a job-free launch context. This probe creates and forcibly stops only its own headless fixtures; it does not start or stop the actual shell or WM. Set `$out` to that existing directory, pass a fresh case directory for each run, and check each native exit code before proceeding:

```powershell
node tests/launcher-workspace/prepared-child.mjs $out --emit-native
Push-Location -LiteralPath $out
cl /nologo /std:c++20 /EHsc /Fe:aether-crash-native.exe aether-crash-native.generated.cpp
cl /nologo /std:c++20 /EHsc /Fe:aether-crash-probe-gui.exe aether-crash-native.generated.cpp /link /SUBSYSTEM:WINDOWS /ENTRY:wmainCRTStartup
foreach ($case in 'early','fence','crash','cancel-live','positive') {
    & .\aether-crash-native.exe "--$case" (Join-Path $out $case)
    if ($LASTEXITCODE -ne 0) { throw "Custody fixture $case failed: $LASTEXITCODE" }
}
Pop-Location
```

Require zero job members before create permission (`early`); exact suspended process death with no entry marker after an unsignaled creation fence and actual shell-process exit (`fence`); the same exact cleanup after creation completes without release (`crash`); exact child exit without entry while the shell stays alive inside the completed signal call (`cancel-live`); and a real in-process entry marker plus the exact child still live after stopping the shell between disarm and resume and closing the job (`positive`). The `fence` case pauses after the native create returns but before shipping code sees the return, not inside the kernel. This harness compiles the shell's actual creation fence; its independent owner illustrates Win32 close/resume behavior but does not substitute for the real Qt/WM pipe and focus journey.

## Windows receiving gate (not run by the source lane)

Use an authorized, isolated two-display session with matching Quickshell, Caelestia config plugin, and AetherWM builds. The supported fixture is a direct GUI process, not current Store Notepad, Calculator, browser activation, or an updater. From the fixture directory, build `direct_fixture.cpp` as `AetherWorkspaceDirectFixture.exe`: `cl /nologo /std:c++20 /DUNICODE /D_UNICODE /Fe:AetherWorkspaceDirectFixture.exe direct_fixture.cpp user32.lib /link /SUBSYSTEM:WINDOWS`. Register one plain owned `.lnk` to that executable with no arguments, normal show state and an explicit working directory; let AppsFolder discover it. Keep the fixture isolated and remove only its owned files/preferences.

- Record both monitor/workspace selections and the existing HWNDs from `j/monitors`/`j/clients`. With the preference off, launch the fixture ordinarily and verify no workspace reservation. Close it; enable the per-ID setting. Repeat via explicit `Run normally` with the preference on. No other route or fullscreen action should reserve or move workspaces.
- Launch on the secondary display through search Enter and separately by clicking its row. Use an actual Qt friendly name different from the display's GDI device label. The fixture deliberately chooses primary-display coordinates. Require the new workspace and initial placement to commit before fixture code executes. Verify the exact PID/HWND association and both native geometry and WM membership on the selected display. Existing HWNDs and the lamp on the other display must stay put. Check a different app ID and persisted opt-in.
- For the positive close control, capture native foreground as a same-monitor desktop fallback (or no foreground with the pointer held on the selected monitor). Verify the exact prior workspace returns after the accepted process exits. As separate negatives, activate an unrelated HWND before its focus event is applied, both on the same monitor and on another monitor; also navigate away and back or put independent managed contents on the temporary workspace. Verify native foreground as well as WM readback. None may be overwritten.
- Check refusal of an already-running fixture, packaged entry, shortcut with arguments/run-as, hot-unplugged screen during preparation and after the prepared frame, occupied allocator/cap, and preflight user navigation. Compare the default installed pair against an isolated non-installed instance of the real WM; do not use a substitute server. In a controlled paired build, terminate only the owned Quickshell fixture at independent barriers before creation completion, after `prepared`, after `commit` but before final `release`, after the WM accepts final release, and after fixture entry. Observe the exact process handle and execution marker independently from the pipe; the first three must not run. The last two must be allowed to run and stay alive after shell death. Check a genuine expired commit/refused release and separately lose only the final WM acknowledgement after release: the latter must not cancel or retry a running app. An ambiguous child delegate must not associate or be killed/relaunched.

## Limits and trust

Only a fresh directly spawned local GUI executable (or a plain deterministic filesystem shortcut to one) is a candidate. The ordinary DesktopEntry path is unchanged. Trust is the default installer location rooted at native `FOLDERID_LocalAppData`, not the pipe name, `PATH`, settings, or a path supplied over IPC. The actual connected process must have the same user SID and session and be the installed AetherWM image. This is not mutual distrust of arbitrary code already running as that Windows user or modifying the user-owned install root. Other installation roots fail closed. Existing rules remain authoritative; no user workspace slots are repurposed.

The v4 pair refuses mismatched peers, including v3 (which could signal before retiring the shell job handle), and Quickshell already in an unrelated Windows job. The shell permits 1.75 s between `observed` and final consent; the WM bounds preparation/consent to 2 s. These are admission deadlines, not cleanup deadlines. The unnamed, non-inherited job is armed before creation, and AetherWM confirms it holds a duplicate before Quickshell can call `CreateProcessW` with `PROC_THREAD_ATTRIBUTE_JOB_LIST` (attribute) and `CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT` (flags). On refusal/disconnect, the request worker retains the armed job until the creation-completion event or the exact Quickshell process has signaled. The event acknowledges both no further creation and successful retirement of the shell's own job handle, including refusal before creation. At `prepared`, AetherWM verifies the exact new direct child, its sole thread, and sole job membership. The WM receives no executable path or arguments and acquires no rights beyond the paired peer's supplied handles. It recognizes only the installed sibling `qs.exe` or `qsw.exe` in the same Windows session, not a name or path from the pipe.

`commit` grants placement, not execution. The shell revalidates and sends `release`; AetherWM revalidates the live lease and peer before accepting that final release. Only the live WM may disarm and call `ResumeThread`, or cancel the exact unresumed child if native release fails. The app retains a Windows job membership without kill-on-close; there is no Win32 detach from an assigned job. Once release is accepted, later shell failure or loss of the final reply can neither interrupt that continuation nor kill or retry an app. Post-release placement and exit observation keep only query/synchronize rights. Deferred workspace cleanup is still limited to the exact inactive, empty, unnamed, unconfigured tail.

The guarantee targets one abrupt Quickshell failure with its independent AetherWM request worker and Windows process/job/wait semantics intact. It does not guarantee recovery for concurrent WM death in its disarm/resume interval, host/OS failure, injected external process/thread/job operations, or failures of both exact termination and rearming APIs. Each side checks the kernel-reported same-account and same-session installed peer; this trust root does not defend against same-account installed-code replacement. No headless or host-facade test substitutes for the installed paired Windows gate.
