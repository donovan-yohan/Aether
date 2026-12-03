//! One-use placement on an authenticated local connection. Only the adjacent chooser can
//! be started here, never the selected executable.
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows::Win32::Foundation::{
    CompareObjectHandles, DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, HANDLE, HWND,
};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::WindowManager;
use crate::window_manager_event::WindowManagerEvent;
use crate::windows_api::WindowsApi;

#[path = "../../../open_floating_native.rs"]
mod native;
pub(super) use native::PREFIX;
use native::*;

// Match WindowsApi::window_thread_process_id and TopLevelObservation: (PID, TID).
type Owner = (u32, u32);
const MAX_PENDING: usize = 8;
static SLOT: Mutex<Option<Reservation>> = Mutex::new(None);

fn same_chooser_image(wm: &Path, candidate: &Path) -> bool {
    same_path(&wm.with_file_name("aetherwmc.exe"), candidate)
}

/// The adjacent CLI's only GUI is the chooser and its native prompts. Identify
/// their process image, not a generic dialog class, mutable title, or HWND/PID
/// recorded after the first Show. This also covers a directly invoked chooser.
pub(crate) fn is_chooser_window(hwnd: isize) -> bool {
    static WM_IMAGE: LazyLock<Option<std::path::PathBuf>> =
        LazyLock::new(|| image(unsafe { GetCurrentProcess() }));
    let Some(wm) = WM_IMAGE.as_deref() else {
        return false;
    };
    let owner = WindowsApi::window_thread_process_id(hwnd);
    owner.1 != 0
        && process(owner.0, false).is_some_and(|p| {
            image(raw(&p)).is_some_and(|candidate| same_chooser_image(wm, &candidate))
                && alive(&p)
                && WindowsApi::window_thread_process_id(hwnd) == owner
        })
}

fn chooser_command(wm: &Path) -> Command {
    let mut command = Command::new(wm.with_file_name("aetherwmc.exe"));
    command
        .args(["open-floating", "--choose", "--wait-for-parent"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0);
    command
}

/// The bind and IPC action can open the chooser, but cannot select an executable.
pub(super) fn dispatch_chooser(arg: &str) -> std::io::Result<()> {
    if !arg.trim().is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "openfloating takes no arguments",
        ));
    }
    // Do not block the bind worker on the dialog, a Shell warning, or an admission receipt.
    static CHOOSER: Mutex<Option<Child>> = Mutex::new(None);
    let mut child = CHOOSER.lock();
    if let Some(running) = child.as_mut()
        && running.try_wait()?.is_none()
    {
        return Ok(());
    }
    let mut chooser = chooser_command(&std::env::current_exe()?).spawn()?;
    // The hook/IPC worker is not always entitled to foreground. Only grant to
    // this child, before it shows UI, and leave activation to Windows on denial.
    if let Err(error) = unsafe { AllowSetForegroundWindow(chooser.id()) } {
        tracing::debug!(%error, "open floating: Windows did not transfer foreground permission");
    }
    drop(chooser.stdin.take());
    *child = Some(chooser);
    Ok(())
}

struct Root {
    event: WindowManagerEvent,
    owner: Owner,
    child: OwnedHandle,
    thread: OwnedHandle,
}

impl Root {
    fn still_owns(&self) -> bool {
        alive(&self.child)
            && alive(&self.thread)
            && root_owner(self.event.hwnd()) == Some(self.owner)
    }
}

struct Reservation {
    launcher: OwnedHandle,
    pid: u32,
    earliest: u64,
    image: PinnedExe,
    expires: Instant,
    phase: Phase,
}

struct HeldRoot {
    root: Root,
    kind: std::mem::Discriminant<WindowManagerEvent>,
}

enum Phase {
    AwaitingShell(Vec<HeldRoot>),
    Bound(OwnedHandle),
    Admitted(Root, isize, usize),
    Refused(Vec<HeldRoot>),
}

impl Reservation {
    fn live(&self) -> bool {
        Instant::now() < self.expires && alive(&self.launcher)
    }

    fn root(&self, event: WindowManagerEvent) -> Option<Root> {
        let owner @ (pid, tid) = root_owner(event.hwnd())?;
        let child = process(pid, false)?;
        match &self.phase {
            Phase::Bound(exact) => {
                if !unsafe { CompareObjectHandles(raw(exact), raw(&child)).as_bool() } {
                    return None;
                }
            }
            Phase::AwaitingShell(_) => {
                self.direct_image(&child)?;
            }
            _ => return None,
        }
        let thread = unsafe {
            OwnedHandle::from_raw_handle(
                OpenThread(
                    THREAD_SYNCHRONIZE | THREAD_QUERY_LIMITED_INFORMATION,
                    false,
                    tid,
                )
                .ok()?
                .0,
            )
        };
        if unsafe { GetProcessIdOfThread(raw(&thread)) } != pid {
            return None;
        }
        let root = Root {
            event,
            owner,
            child,
            thread,
        };
        root.still_owns().then_some(root)
    }

    fn direct_image(&self, child: &OwnedHandle) -> Option<()> {
        let pid = unsafe { GetProcessId(raw(child)) };
        let born = stamp(raw(child))?;
        if pid == 0
            || born < self.earliest
            || born <= stamp(raw(&self.launcher))?
            || session(pid)? != session(self.pid)?
            || !direct_parent(pid, self.pid)
        {
            return None;
        }
        same_medium_user(raw(child))?;
        let path = image(raw(child))?;
        let observed = PinnedExe::open(&path)?;
        (observed.id == self.image.id
            && same_path(&observed.path, &self.image.path)
            && alive(child)
            && self.live())
        .then_some(())
    }
}

fn root_owner(hwnd: isize) -> Option<Owner> {
    let hwnd = HWND(hwnd as _);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool()
            || !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || GetAncestor(hwnd, GA_ROOT) != hwnd
            || GetWindow(hwnd, GW_OWNER).is_ok()
        {
            return None;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
            return None;
        }
    }
    let owner = WindowsApi::window_thread_process_id(hwnd.0 as isize);
    (owner.0 != 0 && owner.1 != 0).then_some(owner)
}

fn direct_parent(pid: u32, parent: u32) -> bool {
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut step = unsafe { Process32FirstW(raw(&snapshot), &mut entry) };
    while step.is_ok() {
        if entry.th32ProcessID == pid {
            return entry.th32ParentProcessID == parent;
        }
        step = unsafe { Process32NextW(raw(&snapshot), &mut entry) };
    }
    false
}

fn duplicate(peer: &OwnedHandle, from: HANDLE, access: u32) -> Option<OwnedHandle> {
    let mut result = HANDLE::default();
    unsafe {
        DuplicateHandle(
            raw(peer),
            from,
            GetCurrentProcess(),
            &mut result,
            access,
            false,
            DUPLICATE_HANDLE_OPTIONS(0),
        )
        .ok()?;
        Some(OwnedHandle::from_raw_handle(result.0))
    }
}

fn eligible_wm(wm: &WindowManager) -> bool {
    // Rule matching needs the authenticated HWND; reservation and Shell binding do not have it.
    !wm.is_paused && !crate::quit::requested() && wm.focused_workspace().is_ok()
}

fn prepare(pipe: HANDLE, wm: &Arc<Mutex<WindowManager>>, first: &str) -> Option<Instant> {
    let deadline = Instant::now() + HANDSHAKE;
    let supplied = handle_number(first.strip_prefix(PREFIX)?.strip_suffix('\n')?)?;
    let (pid, launcher) = paired_peer(pipe, true, "aetherwmc.exe")?;
    let selected = duplicate(&launcher, supplied, 0x80)?; // FILE_READ_ATTRIBUTES only
    let pinned = PinnedExe::open(&final_path(raw(&selected))?)?;
    if file_id(raw(&selected))? != pinned.id {
        return None;
    }
    let wm = wm.try_lock_until(deadline)?;
    let mut slot = SLOT.lock();
    if slot.is_some() || !eligible_wm(&wm) || !alive(&launcher) || Instant::now() >= deadline {
        return None;
    }
    let expires = Instant::now() + LIFETIME;
    *slot = Some(Reservation {
        launcher,
        pid,
        image: pinned,
        expires,
        earliest: as_u64(unsafe { GetSystemTimeAsFileTime() }),
        phase: Phase::AwaitingShell(Vec::new()),
    });
    Some(expires)
}

pub(super) fn serve(pipe: HANDLE, wm: &Arc<Mutex<WindowManager>>, first: &str) {
    if nowait(pipe).is_none() {
        return;
    }
    let Some(expires) = prepare(pipe, wm, first) else {
        write_line(pipe, b"refused\n");
        return;
    };
    let child = write_line(pipe, b"reserved\n")
        .then(|| read_line(pipe, expires))
        .flatten();
    {
        // Replay the recorded events in original order under the same manager lock as
        // native events. No wait for the Shell or the pipe happens under this lock.
        let mut wm = wm.lock();
        let pending = {
            let mut slot = SLOT.lock();
            let Some(reservation) = slot.as_mut() else {
                return;
            };
            let exact = child
                .as_deref()
                .and_then(|s| handle_number(s.strip_prefix("child ")?))
                .and_then(|handle| {
                    duplicate(
                        &reservation.launcher,
                        handle,
                        (PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION).0,
                    )
                })
                .filter(|child| reservation.direct_image(child).is_some() && eligible_wm(&wm));
            match std::mem::replace(&mut reservation.phase, Phase::Refused(Vec::new())) {
                Phase::AwaitingShell(events) => {
                    if let Some(exact) = exact {
                        reservation.phase = Phase::Bound(exact);
                    }
                    events
                }
                Phase::Refused(events) => events,
                _ => unreachable!("only this worker binds its Shell child"),
            }
        };
        for held in pending {
            if held.root.still_owns() {
                if let Err(error) = wm.process_event(held.root.event) {
                    tracing::warn!(%error, "open floating: could not replay first admission");
                }
            }
        }
    }
    let mut floated = false;
    while Instant::now() < expires
        && unsafe { PeekNamedPipe(pipe, None, 0, None, None, None) }.is_ok()
    {
        if let Some(wm) = wm.try_lock() {
            let slot = SLOT.lock();
            let Some(reservation) = slot.as_ref().filter(|r| r.live()) else {
                break;
            };
            match &reservation.phase {
                Phase::Bound(child) if alive(child) => (),
                Phase::Admitted(root, mon, ws) => {
                    floated = root.still_owns()
                        && physical_monitor(root.event.hwnd()) == *mon
                        && wm
                            .monitors()
                            .iter()
                            .find(|m| m.id == *mon)
                            .and_then(|m| m.workspaces().get(*ws))
                            .is_some_and(|space| {
                                space
                                    .floating_windows()
                                    .iter()
                                    .any(|w| w.hwnd == root.event.hwnd())
                            });
                    break;
                }
                _ => break,
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // The registration is connection-owned, even after a lost reply or timeout.
    SLOT.lock().take();
    write_line(
        pipe,
        if floated {
            b"floated\n"
        } else {
            b"unconfirmed\n"
        },
    );
}

// This is entered only by the ordinary, unmanaged, should_manage-tested event
// path before it can choose a monitor or submit a first layout write.
fn observation_matches(event: WindowManagerEvent, owner: Owner) -> bool {
    !matches!(event, WindowManagerEvent::TopLevelObservation(_, _, captured, _) if captured != owner)
}

fn physical_monitor(hwnd: isize) -> isize {
    unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONULL) }.0 as isize
}

pub(crate) fn defer(
    wm: &WindowManager,
    event: WindowManagerEvent,
    original: WindowManagerEvent,
    first_owner: Option<Owner>,
) -> bool {
    let mut slot = SLOT.lock();
    let Some(reservation) = slot.as_mut().filter(|r| r.live()) else {
        return false;
    };
    if !matches!(reservation.phase, Phase::AwaitingShell(_)) {
        return false;
    }
    if wm
        .monitors()
        .iter()
        .flat_map(|m| m.workspaces())
        .any(|ws| ws.contains_window(event.hwnd()))
    {
        return false;
    }
    let Some(root) = reservation.root(original) else {
        return false;
    };
    if first_owner.is_some_and(|owner| owner != root.owner)
        || !observation_matches(original, root.owner)
    {
        return false;
    }
    if let Phase::AwaitingShell(events) = &mut reservation.phase {
        // An ignored Uncloak cannot stand in for a later Show. Coalesce only
        // equivalent admission paths, and replay the untouched ingress event.
        let kind = std::mem::discriminant(&event);
        if events.iter().any(|old| {
            old.root.event.hwnd() == root.event.hwnd() && old.root.owner == root.owner && old.kind == kind
        }) {
            return true;
        }
        if events.len() < MAX_PENDING {
            events.push(HeldRoot { root, kind });
            return true;
        }
        reservation.phase = Phase::Refused(std::mem::take(events));
    }
    false
}

pub(crate) enum Claim {
    Admitted(Owner),
    Refused(Owner),
    RootLost,
}

/// None is unrelated. A refusal spends the grant and carries only the exact
/// owner to ordinary admission, which must select a fresh physical route.
pub(crate) fn claim(
    wm: &WindowManager,
    event: WindowManagerEvent,
    original: WindowManagerEvent,
    monitor: usize,
    workspace: usize,
    retains_legacy_placement: bool,
) -> Option<Claim> {
    let mut slot = SLOT.lock();
    let reservation = slot.as_mut().filter(|r| r.live())?;
    if !matches!(reservation.phase, Phase::Bound(_)) {
        return None;
    }
    let root = reservation.root(event)?;
    if !observation_matches(original, root.owner) || !root.still_owns() {
        return None;
    }
    let physical = physical_monitor(event.hwnd());
    let allows_placement = retains_legacy_placement
        && eligible_wm(wm)
        && physical != 0
        && wm.monitors().get(monitor).is_some_and(|m| m.id == physical)
        && super::rules::open_floating_allows_window(event.window());
    let current = physical_monitor(event.hwnd());
    if !root.still_owns() {
        reservation.phase = Phase::Refused(Vec::new());
        return Some(Claim::RootLost);
    }
    if !allows_placement || current != physical || Instant::now() >= reservation.expires {
        // Leave this exact root on ordinary policy, never promote a later root.
        reservation.phase = Phase::Refused(Vec::new());
        return Some(Claim::Refused(root.owner));
    }
    let owner = root.owner;
    reservation.phase = Phase::Admitted(root, physical, workspace);
    Some(Claim::Admitted(owner))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ApplicationIdentifier;
    use crate::core::config_generation::{IdWithIdentifier, MatchingRule, MatchingStrategy, WorkspaceMatchingRule};
    use crate::hypr::{conf::HyprConf, rules};

    #[test]
    fn chooser_image_is_adjacent_not_a_generic_dialog_identity() {
        let wm = Path::new(r"C:\Program Files\Aether\aetherwm.exe");
        assert!(same_chooser_image(wm, Path::new(r"c:\program files\aether\AETHERWMC.EXE")));
        for other in [r"C:\Other\aetherwmc.exe", r"C:\Program Files\Aether\aetherwm.exe",
                      r"C:\Program Files\Aether\SnippingTool.exe"] {
            assert!(!same_chooser_image(wm, Path::new(other)), "{other}");
        }
    }

    #[test]
    fn dispatcher_opens_only_the_adjacent_chooser() {
        let conf = HyprConf::parse_str(
            "bindd = SUPER SHIFT, O, Open Floating, openfloating\n",
            Path::new("."),
        );
        assert!(conf.errors.is_empty());
        assert_eq!(conf.binds.len(), 1);
        assert_eq!(conf.binds[0].description.as_deref(), Some("Open Floating"));
        assert_eq!(conf.binds[0].dispatcher, "openfloating");
        assert!(conf.binds[0].arg.is_empty());

        let wm = Path::new(r"C:\Program Files\Aether & tools\aetherwm.exe");
        let cmd = chooser_command(wm);
        assert_eq!(cmd.get_program(), wm.with_file_name("aetherwmc.exe"));
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["open-floating", "--choose", "--wait-for-parent"]
        );
        assert_eq!(
            dispatch_chooser(r"C:\Program Files\Other\example.exe")
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput,
        );
    }

    fn configure(extra: &str) {
        let conf = HyprConf::parse_str(
            &format!("windowrule = float, class:^(taskmgr|Taskmgr)$\n\
                windowrule = tile, title:^Tile another app$\n\
                windowrule = size 800 600, title:^Size another app$\n\
                windowrule = workspace 3 silent, title:^Move another app$\n{extra}"),
            std::path::Path::new("."),
        );
        assert!(conf.errors.is_empty(), "{:?}", conf.errors);
        assert_eq!(rules::set_rules(&conf.window_rules, vec![]), 4 + usize::from(!extra.is_empty()));
    }

    fn wm_rule(title: &str) -> WorkspaceMatchingRule {
        WorkspaceMatchingRule {
            monitor_index: 0,
            workspace_index: 1,
            initial_only: true,
            matching_rule: MatchingRule::Simple(IdWithIdentifier {
                kind: ApplicationIdentifier::Title,
                id: title.into(),
                matching_strategy: Some(MatchingStrategy::Equals),
            }),
        }
    }

    struct Cleanup(Vec<WorkspaceMatchingRule>);
    impl Cleanup {
        fn new() -> Self {
            Self(std::mem::take(&mut *crate::WORKSPACE_MATCHING_RULES.lock()))
        }
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            rules::set_rules(&[], vec![]);
            *crate::WORKSPACE_MATCHING_RULES.lock() = std::mem::take(&mut self.0);
        }
    }

    #[test]
    fn unrelated_placement_rules_do_not_block_reservation_or_bind() -> color_eyre::Result<()> {
        let _rules = rules::TEST_RULES.lock();
        let _cleanup = Cleanup::new();
        let socket = std::env::temp_dir().join(format!("aof-{}.sock", uuid::Uuid::new_v4()));
        let mut wm = WindowManager::new(crossbeam_channel::unbounded().1, Some(socket.clone()))?;
        wm.monitors_mut().push_back(crate::monitor::Monitor::new(
            1, Default::default(), Default::default(), "test".into(), String::new(), String::new(), None,
        ));
        let no_rules = eligible_wm(&wm);
        configure("");
        crate::WORKSPACE_MATCHING_RULES.lock().push(wm_rule("Other app"));
        let with_rules = eligible_wm(&wm);
        drop(wm);
        let _ = std::fs::remove_file(socket);
        assert!(no_rules, "no-rule control");
        assert!(with_rules, "unrelated placement rules must not refuse reservation or bind");
        Ok(())
    }

    #[test]
    fn only_rules_matching_this_hwnd_can_block_its_claim() -> color_eyre::Result<()> {
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
        let _rules = rules::TEST_RULES.lock();
        let _cleanup = Cleanup::new();
        // This native matcher check needs a real HWND, not a visible/input desktop.
        let target = TestWindow(unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"),
                windows::core::w!("Aether OpenFloat fixture"), WS_POPUP,
                37, 61, 377, 239, None, None, None, None)?
        });
        let matches_no_conflict = || rules::open_floating_allows_window(target.0.into());
        assert!(matches_no_conflict(), "no-rule control");
        configure("");
        crate::WORKSPACE_MATCHING_RULES.lock().push(wm_rule("Other app"));
        assert!(matches_no_conflict(), "rules for other windows must not block this one");

        for (effect, expected) in [
            ("float", true), ("setfloating", true), ("noanim", true), ("tile", false),
            ("size 800 600", false), ("workspace 3 silent", false), ("monitor 1", false), ("float off", false),
        ] {
            configure(&format!("windowrule = {effect}, title:^Aether OpenFloat fixture$\n"));
            assert_eq!(matches_no_conflict(), expected, "matching effect after rules change: {effect}");
        }
        configure("");
        crate::WORKSPACE_MATCHING_RULES.lock().push(wm_rule("Aether OpenFloat fixture"));
        assert!(!matches_no_conflict(), "a matching WM workspace rule must win");
        Ok(())
    }

    #[test]
    fn already_floating_target_needs_no_restore_or_layout_update() {
        let mut workspace = crate::workspace::Workspace::default();
        let target = crate::Window::from(101);
        let peer = crate::Window::from(102);
        workspace.new_container_for_window(peer);
        workspace.floating_windows_mut().push_back(target);

        // None is what makes the rule worker return before any workspace update.
        assert_eq!(workspace.set_rule_floating(target.hwnd, true, true, |_| {
            panic!("an already-floating window must not need restoration");
        }), None);
        assert_eq!(workspace.floating_windows().len(), 1);
        assert_eq!(workspace.floating_windows().front(), Some(&target));
        assert!(!workspace.contains_managed_window(target.hwnd));
        assert_eq!(workspace.focused_container().unwrap().focused_window(), Some(&peer));
    }

    #[test]
    fn ordinary_launcher_does_not_route_a_legacy_float_rule() -> color_eyre::Result<()> {
        let _rules = rules::TEST_RULES.lock();
        let _cleanup = Cleanup::new();
        let target = unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"),
                windows::core::w!("Aether legacy float fixture"), WS_POPUP,
                37, 61, 377, 239, None, None, None, None)?
        };
        let window = crate::Window::from(target);
        let before = (rules::launcher_allows_new_window(window), rules::legacy_float_rule(window));
        crate::FLOATING_APPLICATIONS.lock().push(wm_rule("Aether legacy float fixture").matching_rule);
        let during = (rules::launcher_allows_new_window(window), rules::legacy_float_rule(window));
        crate::FLOATING_APPLICATIONS.lock().pop();
        let after = (rules::launcher_allows_new_window(window), rules::legacy_float_rule(window));
        unsafe { DestroyWindow(target)? };
        assert_eq!(before, (true, Some(false)));
        assert_eq!(during, (false, Some(true)));
        assert_eq!(after, before);
        Ok(())
    }
}
