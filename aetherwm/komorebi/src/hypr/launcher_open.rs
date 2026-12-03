//! Open on an existing selection. This path never allocates a workspace and has no
//! return-on-exit handler. Process creation/cancellation stays in the v4 custodian.
use super::*;
use crate::window::Window;
use std::num::NonZeroU64;

#[derive(Clone)]
pub(super) struct Target {
    pub origin: Location,
    pub navigation: u64,
    pub device: Arc<str>,
    pub launcher: isize,
    pub parent: u32,
}

impl Target {
    // Preparation still needs the original input/navigation. After resume the
    // process is irrevocably launched: read only the captured destination, not
    // the current foreground, pointer, or globally focused monitor.
    fn destination(&self, wm: &WindowManager) -> Option<(usize, usize)> {
        let i = monitor_index(wm, self.origin.monitor, &self.device)?;
        let m = &wm.monitors()[i];
        let slot = m.focused_workspace_idx();
        (!wm.is_paused
            && !crate::quit::requested()
            && on_associated_desktop(wm)
            && !super::super::special::overlays_monitor(i, m.id)
            && location(m, slot) == Some(self.origin))
        .then_some((i, slot))
    }
    fn route(&self, wm: &WindowManager) -> Option<(usize, usize)> {
        self.destination(wm)
            .filter(|_| self.navigation == observe_wm(wm))
    }
    fn launcher_active(&self) -> bool {
        foreground_witness().is_some_and(|f| {
            f.hwnd.0 as isize == self.launcher
                && f.owner.0 == self.parent
                && f.monitor == self.origin.monitor
        })
    }
}

struct Startup {
    target: Target,
    pid: u32,
    process: Arc<OwnedHandle>,
    first: Option<FirstRoot>,
}

struct FirstRoot {
    hwnd: isize,
    owner: (u32, u32),
    eligible: bool,
}
static STARTUP: Mutex<Option<Startup>> = Mutex::new(None);

pub(super) fn initial_placement(
    wm: &WindowManager,
    hwnd: isize,
) -> Option<ExistingWorkspacePlacement> {
    let mut startup = STARTUP.lock();
    let s = startup.as_mut()?;
    let native = HWND(hwnd as _);
    let owner = WindowsApi::window_thread_process_id(hwnd);
    if owner.0 != s.pid
        || owner.1 == 0
        || !alive(&s.process)
        || unsafe { GetAncestor(native, GA_ROOT) != native || GetWindow(native, GW_OWNER).is_ok() }
        || !Window::from(hwnd).is_visible()
    {
        return None;
    }
    let pair = s.target.destination(wm)?;
    // A nonordinary target or a conflicting app rule stays on the ordinary
    // admission path. Consume the first root even then; a later one cannot redeem it.
    let first = s.first.get_or_insert_with(|| {
        let monitor = &wm.monitors()[pair.0];
        let workspace = &monitor.workspaces()[pair.1];
        FirstRoot {
            hwnd,
            owner,
            eligible: !monitor.desktop_reveal.is_active()
                && workspace.tile
                && workspace.monocle_container.is_none()
                && workspace.maximized_window.is_none()
                && workspace.preselected_container_idx.is_none()
                && policy::initial_placement_may_route(wm.known_hwnds.get(&hwnd).copied(), pair)
                && !workspace.containers().iter().any(|container| container.locked)
                && super::super::rules::launcher_allows_new_window(Window::from(hwnd)),
        }
    });
    (first.eligible
        && (first.hwnd, first.owner) == (hwnd, owner)
        && policy::initial_placement_may_route(wm.known_hwnds.get(&hwnd).copied(), pair))
        .then_some((pair, owner))
}

pub(super) fn placement_failed(hwnd: isize, owner: (u32, u32)) {
    if let Some(first) = STARTUP.lock().as_mut().and_then(|s| s.first.as_mut())
        && (first.hwnd, first.owner) == (hwnd, owner)
    {
        first.eligible = false;
    }
}

fn alive(process: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(raw(process), 0) == WAIT_TIMEOUT }
}

#[path = "launcher_bring.rs"]
mod bring;

struct Existing {
    window: Window,
    owner: (u32, u32),
    pair: (usize, usize),
    display: isize,
    device: String,
    workspace: NonZeroU64,
}

impl Existing {
    fn roots(wm: &WindowManager, pid: u32) -> Vec<((usize, usize), isize, (u32, u32))> {
        wm.known_hwnds
            .iter()
            .filter_map(|(&hwnd, &pair)| {
                let native = HWND(hwnd as _);
                let owner = WindowsApi::window_thread_process_id(hwnd);
                (owner.0 == pid
                    && owner.1 != 0
                    && unsafe {
                        GetAncestor(native, GA_ROOT) == native
                            && GetWindow(native, GW_OWNER).is_err()
                    })
                .then_some((pair, hwnd, owner))
            })
            .collect()
    }

    fn capture(
        wm: &mut WindowManager,
        pid: u32,
        unique: bool,
        local: bool,
        here: (usize, usize),
    ) -> Option<Self> {
        // Known membership plus the live root owner, not a title, native rectangle or exe name.
        let mut windows = Self::roots(wm, pid);
        windows.sort_by_key(|&(pair, hwnd, _)| (pair != here, pair, hwnd));
        let &(pair, hwnd, owner) = windows.first()?;
        if (unique && windows.len() != 1) || (local && pair != here) {
            return None;
        }
        let m = wm.monitors_mut().get_mut(pair.0)?;
        let display = m.id;
        let device = native_device(display)?;
        let ws = m.workspaces_mut().get_mut(pair.1)?;
        let workspace = ws.drag_route_identity.capture()?;
        let result = Self {
            window: Window::from(hwnd),
            owner,
            pair,
            display,
            device,
            workspace,
        };
        result.valid(wm, local).then_some(result)
    }

    fn valid(&self, wm: &WindowManager, local: bool) -> bool {
        let Some(i) = monitor_index(wm, self.display, &self.device) else {
            return false;
        };
        let m = &wm.monitors()[i];
        let Some(ws) = m.workspaces().get(self.pair.1) else {
            return false;
        };
        i == self.pair.0
            && ws.drag_route_identity.get() == Some(self.workspace)
            && !super::super::special::overlays_monitor(i, self.display)
            && ws.member_windows().any(|w| w.hwnd == self.window.hwnd)
            && wm.known_hwnds.get(&self.window.hwnd) == Some(&self.pair)
            && wm
                .desktop_presentation_owners
                .as_ref()
                .and_then(|owners| owners.get(&self.window.hwnd))
                == Some(&self.owner)
            && WindowsApi::window_thread_process_id(self.window.hwnd) == self.owner
            && (!local
                || (m.focused_workspace_idx() == self.pair.1
                    && self.window.visible_workspace_owner() == Some(self.owner)
                    && exact_window_monitor(self.window.hwnd) == self.display))
    }
}

fn released(pipe: HANDLE, deadline: Instant) -> bool {
    reply(pipe, "commit\n") && receive_line(pipe, deadline).as_deref() == Some("release\n")
}

fn visit(
    pipe: HANDLE,
    shared: &Arc<Mutex<WindowManager>>,
    target: &Target,
    custody: &CreationCustody,
    process: OwnedHandle,
    verb: &str,
    deadline: Instant,
) -> &'static str {
    let local = verb == "local";
    let unique = verb != "visit";
    let pid = unsafe { GetProcessId(raw(&process)) };
    if pid == 0 || !alive(&process) {
        return "unsupported\n";
    }
    let input = WindowsApi::launcher_input_tick();
    let existing = {
        let Some(mut wm) = shared.try_lock_until(deadline) else {
            return "changed\n";
        };
        let Some(here) = target.route(&wm) else {
            return "changed\n";
        };
        let Some(window) = Existing::capture(&mut wm, pid, unique, local, here) else {
            return "unsupported\n";
        };
        window
    };
    if !released(pipe, deadline) {
        return "changed\n";
    }
    let Some(mut wm) = shared.try_lock_until(deadline) else {
        return "changed\n";
    };
    if target.route(&wm).is_none()
        || !existing.valid(&wm, local)
        || !alive(&process)
        || !alive(&custody.peer)
        || !target.launcher_active()
        || Instant::now() >= deadline
    {
        return "changed\n";
    }
    // A second eligible HWND can appear without changing navigation or the first HWND's owner.
    if unique
        && !Existing::capture(&mut wm, pid, true, local, existing.pair).is_some_and(|only| {
            only.window.hwnd == existing.window.hwnd && only.owner == existing.owner
        })
    {
        return "changed\n";
    }
    if unique {
        let Some(here) = target.route(&wm) else {
            return "changed\n";
        };
        if existing.pair != here {
            if verb != "bring" {
                return "unsupported\n";
            }
            let consent = || {
                input.is_some()
                    && WindowsApi::launcher_input_tick() == input
                    && native_device(existing.display).as_deref() == Some(&existing.device)
                    && native_device(target.origin.monitor).as_deref()
                        == Some(target.device.as_ref())
                    && target.launcher_active()
                    && alive(&process)
                    && alive(&custody.peer)
                    && Instant::now() < deadline
            };
            let result = bring::transfer(&mut wm, &existing, here, consent);
            if wm.known_hwnds.get(&existing.window.hwnd) == Some(&here) {
                publish_launcher_membership(&wm);
            }
            if result != "placed\n" {
                return result;
            }
        }
        // A layout can settle asynchronously. While this *same request* is live, allow a
        // short read-only presentation wait outside the WM lock. New input, foreground,
        // route or owner ends consent. No focus job is enqueued, including on timeout.
        let until = deadline.min(Instant::now() + Duration::from_millis(240));
        let owned = |wm: &WindowManager| {
            target.route(wm) == Some(here)
                && target.launcher_active()
                && Instant::now() < deadline
                && alive(&process)
                && alive(&custody.peer)
                && wm
                    .desktop_presentation_owners
                    .as_ref()
                    .and_then(|m| m.get(&existing.window.hwnd))
                    == Some(&existing.owner)
                && wm.known_hwnds.get(&existing.window.hwnd) == Some(&here)
                && wm.monitors()[here.0].workspaces()[here.1]
                    .member_windows()
                    .any(|w| w.hwnd == existing.window.hwnd)
                && WindowsApi::window_thread_process_id(existing.window.hwnd) == existing.owner
        };
        let presented = || {
            existing.window.visible_workspace_owner() == Some(existing.owner)
                && exact_window_monitor(existing.window.hwnd) == target.origin.monitor
        };
        loop {
            if !owned(&wm)
                || input.is_none()
                || WindowsApi::launcher_input_tick() != input
                || Instant::now() >= until
            {
                return "unconfirmed\n";
            }
            if presented() {
                break;
            }
            if existing.pair == here {
                return "unsupported\n";
            }
            drop(wm);
            std::thread::sleep(Duration::from_millis(8));
            let Some(next) = shared.try_lock_until(until) else {
                return "unconfirmed\n";
            };
            wm = next;
        }
        if Existing::roots(&wm, pid) != [(here, existing.window.hwnd, existing.owner)] {
            return "unconfirmed\n";
        }
        if WindowsApi::activate_launcher_window(existing.window.hwnd, || {
            Instant::now() < until
                && WindowsApi::launcher_input_tick() == input
                && owned(&wm)
                && presented()
        }) && foreground_witness().is_some_and(|f| {
            f.hwnd.0 as isize == existing.window.hwnd
                && f.owner == existing.owner
                && f.monitor == target.origin.monitor
        }) && presented()
            && target.route(&wm) == Some(here)
        {
            wm.focus_existing_monitor(here.0);
            publish_launcher_membership(&wm);
            return "visited\n";
        }
        return "unconfirmed\n";
    }
    // Only the explicit visit route may reconcile to another workspace.
    if !existing.valid(&wm, false) || input.is_none() || WindowsApi::launcher_input_tick() != input
    {
        return "changed\n";
    }
    if wm
        .perform_reconciliation(existing.window, existing.pair)
        .is_err()
    {
        return "unconfirmed\n";
    }
    if WindowsApi::window_thread_process_id(existing.window.hwnd) != existing.owner
        || (!existing.window.is_focused() && !target.launcher_active())
    {
        return "unconfirmed\n";
    }
    if existing.window.focus(false).is_ok() && existing.window.is_focused() {
        "visited\n"
    } else {
        "unconfirmed\n"
    }
}

pub(super) fn serve(
    pipe: HANDLE,
    shared: &Arc<Mutex<WindowManager>>,
    target: Target,
    custody: CreationCustody,
    earliest: u64,
    deadline: Instant,
) {
    let Some(line) = receive_line(pipe, deadline) else {
        return;
    };
    let Some((verb, fields)) = line.strip_suffix('\n').and_then(|s| s.split_once(' ')) else {
        return;
    };
    if matches!(verb, "local" | "visit" | "bring") {
        let result = policy::parse_handle(fields)
            .and_then(|h| from_peer(&custody.peer, h))
            .map_or("unsupported\n", |p| {
                visit(pipe, shared, &target, &custody, p, verb, deadline)
            });
        reply(pipe, result);
        return;
    }
    if verb != "prepared" {
        return;
    }
    let Some((pid, process, child)) = policy::prepared_handles(&format!("prepared {fields}\n"))
        .and_then(|h| duplicate_child(&custody, target.parent, h, earliest))
    else {
        return;
    };
    let process = Arc::new(process);
    if !released(pipe, deadline) {
        return;
    }
    {
        let Some(wm) = shared.try_lock_until(deadline) else {
            reply(pipe, "changed\n");
            return;
        };
        let Some((i, _)) = target.route(&wm) else {
            reply(pipe, "changed\n");
            return;
        };
        if !alive(&custody.peer)
            || !alive(&process)
            || !target.launcher_active()
            || Instant::now() >= deadline
        {
            reply(pipe, "changed\n");
            return;
        }
        let mut slot = STARTUP.lock();
        if slot.is_some() {
            reply(pipe, "unsupported\n");
            return;
        }
        // Install exact child placement before resume while the event owner is
        // excluded. No monitor or workspace needs to be focused to route Show.
        *slot = Some(Startup {
            target: target.clone(),
            pid,
            process: process.clone(),
            first: None,
        });
        let resumed = super::super::special::with_canvas_selection(|canvas| {
            canvas.is_none_or(|(m, _)| m != i)
                && !crate::quit::requested()
                && alive(&custody.peer)
                && target.launcher_active()
                && Instant::now() < deadline
                && child.release(&custody.job)
        });
        if !resumed {
            slot.take();
            return;
        }
    }
    drop(custody);
    let until = Instant::now() + SHOW_DEADLINE;
    let mut witness = StartupWitness::default();
    let mut outcome = "unconfirmed\n";
    while Instant::now() < until && alive(&process) {
        std::thread::sleep(Duration::from_millis(40));
        let Some(wm) = shared.try_lock_until(until) else {
            break;
        };
        let slot = STARTUP.lock();
        let Some(startup) = slot.as_ref() else {
            break;
        };
        let Some(pair) = startup.target.destination(&wm) else {
            break;
        };
        if startup.first.as_ref().is_some_and(|first| !first.eligible) {
            break;
        }
        let window = startup.first.as_ref().and_then(|first| {
            (window_matches_slot(&wm, pair, startup.target.origin.monitor, pid, first.hwnd)
                && Window::from(first.hwnd).visible_workspace_owner() == Some(first.owner))
            .then_some(first.hwnd)
        });
        if witness.sample(window, Instant::now()) {
            outcome = "launched\n";
            break;
        }
    }
    STARTUP.lock().take();
    reply(pipe, outcome);
}
