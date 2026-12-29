//! Hyprland's special workspaces (scratchpads): `movetoworkspace special:name` takes the active window out of
//! tiling and hides it; `togglespecialworkspace name` shows that workspace's windows floating, centred on the
//! focused monitor, above everything - or hides them again. While a window belongs to a special workspace komorebi
//! never manages it (`is_special`, checked in `Window::should_manage`).

use std::collections::BTreeMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::Weak;

use parking_lot::Mutex;

use crate::Window;
use crate::core::Rect;
use crate::window_manager::WindowManager;
use crate::window_manager_event::WindowManagerEvent;
use crate::windows_api::WindowsApi;
use crate::winevent_listener;

#[derive(Default)]
struct Special {
    hwnds: Vec<isize>,
    shown: bool,
    /// the monitor it was last shown on (Hyprland binds a special workspace to a monitor)
    monitor: Option<usize>,
}

#[derive(Default)]
struct Specials {
    named: BTreeMap<String, Special>,
    // Only the latest named show can request foreground, even across HWND lanes.
    focus: Option<FocusIntent>,
}

struct FocusIntent {
    name: String,
    hwnd: isize,
    _ticket: Arc<()>,
}

struct PendingFocus {
    ticket: Weak<()>,
    ordinary_epoch: u64,
}

impl PendingFocus {
    fn is_current(&self) -> bool {
        self.ticket.strong_count() != 0
            && self.ordinary_epoch == ORDINARY_FOCUS_EPOCH.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl Specials {
    fn request_focus(&mut self, name: &str, hwnd: isize) -> PendingFocus {
        let ticket = Arc::new(());
        let pending = PendingFocus {
            ticket: Arc::downgrade(&ticket),
            ordinary_epoch: ORDINARY_FOCUS_EPOCH.load(std::sync::atomic::Ordering::Acquire),
        };
        self.focus = Some(FocusIntent {
            name: name.to_owned(),
            hwnd,
            _ticket: ticket,
        });
        pending
    }

    fn remove_hwnd(&mut self, hwnd: isize) {
        if self.focus.as_ref().is_some_and(|focus| focus.hwnd == hwnd) {
            self.focus = None;
        }
        for special in self.named.values_mut() {
            special.hwnds.retain(|h| *h != hwnd);
        }
    }
}

static SPECIALS: LazyLock<Mutex<Specials>> = LazyLock::new(|| Mutex::new(Specials::default()));
static SPECIAL_HWNDS: LazyLock<Mutex<HashSet<isize>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
static ORDINARY_FOCUS_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Retire queued scratchpad activation without changing its layout or taking a workspace lock.
pub(crate) fn ordinary_focus_requested() {
    ORDINARY_FOCUS_EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

static IDS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Hyprland's ids: `special` is -99, named special workspaces -98, -97, ... in order of first use
pub fn special_id(name: &str) -> i64 {
    if name == "special" {
        return -99;
    }
    // an id is only handed out to a name that actually holds a window. Asking after a name that has none (a typo,
    // or a client probing) used to take the next id for good and shift every real special workspace after it.
    let has_windows = SPECIALS
        .lock().named
        .get(name)
        .is_some_and(|s| s.hwnds.iter().any(|h| WindowsApi::is_window(*h)));
    let mut ids = IDS.lock();
    if let Some(i) = ids.iter().position(|n| n == name) {
        return -98 + i as i64;
    }
    if !has_windows {
        return -98 + ids.len() as i64;
    }
    ids.push(name.to_string());
    -98 + (ids.len() - 1) as i64
}

/// (id, "special:name", windows, monitor) of the special workspaces that have windows (hyprctl workspaces)
pub fn workspaces() -> Vec<(i64, String, usize, usize)> {
    let list: Vec<(String, usize, usize)> = SPECIALS
        .lock().named
        .iter()
        .map(|(n, s)| (n.clone(), s.hwnds.iter().filter(|h| WindowsApi::is_window(**h)).count(), s.monitor.unwrap_or(0)))
        .filter(|(_, count, _)| *count > 0)
        .collect();
    list.into_iter().map(|(n, count, m)| (special_id(&n), format!("special:{n}"), count, m)).collect()
}

/// the special workspace shown on a monitor (hyprctl monitors' specialWorkspace)
pub fn shown_on(monitor: usize) -> Option<(i64, String)> {
    let name = SPECIALS.lock().named.iter().find(|(_, s)| s.shown && s.monitor == Some(monitor)).map(|(n, _)| n.clone())?;
    Some((special_id(&name), format!("special:{name}")))
}

/// `activespecial>>special:name,MON` when shown, `activespecial>>,MON` when hidden
fn announce(name: &str, shown: bool, mon: &str) {
    let lines = if shown {
        vec![format!("activespecial>>special:{name},{mon}"), format!("activespecialv2>>{},special:{name},{mon}", special_id(name))]
    } else {
        vec![format!("activespecial>>,{mon}"), format!("activespecialv2>>,,{mon}")]
    };
    super::ipc::broadcast_events(&lines);
}

/// komorebi must leave this window alone (it lives in a special workspace)
pub fn is_special(hwnd: isize) -> bool {
    SPECIAL_HWNDS.lock().contains(&hwnd)
}

fn name_of(name: &str) -> String {
    // strip one prefix: "special:magic" -> "magic", bare "special" -> the unnamed scratchpad. `trim_start_matches`
    // removed it as a *pattern*, so "specialnotes" came out as "notes" (a workspace that never existed)
    let name = name.trim();
    let name = name.strip_prefix("special:").unwrap_or(name);
    let name = if name == "special" { "" } else { name };
    if name.is_empty() { "special".into() } else { name.to_string() }
}

/// the focused monitor's work area (komorebi's idea of it, so bars and gaps are respected)
fn focused_work_area(wm: &Arc<Mutex<WindowManager>>) -> Option<Rect> {
    let wm = wm.lock();
    let monitor = wm.focused_monitor()?;
    Some(monitor.work_area_size)
}

/// Hyprland draws a special workspace a little inset from the monitor; here: 80% of the work area, centred,
/// several windows side by side
fn place(hwnds: &[isize], area: Rect, focus: PendingFocus) -> Option<impl FnOnce() + use<>> {
    let (&last, peers) = hwnds.split_last()?;
    let width = area.right * 8 / 10;
    let height = area.bottom * 8 / 10;
    let left = area.left + (area.right - width) / 2;
    let top = area.top + (area.bottom - height) / 2;
    let gap = 10;
    let each = (width - gap * (hwnds.len() as i32 - 1)) / hwnds.len() as i32;
    let layout = |i| Rect { left: left + i as i32 * (each + gap), top, right: each, bottom: height };
    for (i, &hwnd) in peers.iter().enumerate() {
        Window::from(hwnd).restore();
        let _ = WindowsApi::position_window(hwnd, &layout(i), true, false);
    }
    Window::from(last).restore();
    // The model publishes and retires the only strong reference. Do not take
    // the special lock on this lane, or extend the ticket across a native call.
    Some(WindowsApi::reserve_special_placement(last, layout(peers.len()), move || focus.is_current()))
}

fn prune(special: &mut Special) {
    special.hwnds.retain(|h| WindowsApi::is_window(*h));
}

/// Takes the window out of its workspace now (an Unmanage event would be dropped: komorebi ignores events of
/// windows it must not manage, which a special window already is)
fn untile(wm: &mut WindowManager, hwnd: isize) {
    let on_focused = wm.focused_workspace().map(|w| w.contains_window(hwnd)).unwrap_or(false);
    if on_focused {
        if let Ok(workspace) = wm.focused_workspace_mut() {
            let _ = workspace.remove_window(hwnd);
        }
        let _ = wm.update_focused_workspace(false, false);
    }
}

/// `movetoworkspace(silent) special:name` for the active window
pub fn move_active(wm: &Arc<Mutex<WindowManager>>, name: &str, silent: bool) {
    let Ok(hwnd) = WindowsApi::foreground_window() else { return };
    let apply = move_window(&mut wm.lock(), hwnd, name, silent);
    if let Some(apply) = apply {
        apply();
    }
}

/// Commit membership and reserve the final turn; an idle turn starts after WM unlock.
pub(super) fn move_window(
    wm: &mut WindowManager,
    hwnd: isize,
    name: &str,
    silent: bool,
) -> Option<impl FnOnce() + use<>> {
    let name = name_of(name);
    // already in a special workspace: move it between them
    SPECIALS.lock().remove_hwnd(hwnd);
    canvas_release(hwnd);
    SPECIAL_HWNDS.lock().insert(hwnd);
    untile(wm, hwnd);
    let focused_monitor = wm.focused_monitor_idx();

    let mut specials = SPECIALS.lock();
    let special = specials.named.entry(name.clone()).or_default();
    prune(special);
    special.hwnds.push(hwnd);
    let apply = if special.shown || !silent {
        // Hyprland shows the special workspace when a window is moved there without `silent`
        let was_shown = special.shown;
        special.shown = true;
        let monitor = special.monitor.filter(|_| was_shown).unwrap_or(focused_monitor);
        special.monitor = Some(monitor);
        let hwnds = special.hwnds.clone();
        let focus = specials.request_focus(&name, hwnd);
        drop(specials);
        let display = wm.monitors().get(monitor)?;
        if !was_shown {
            announce(&name, true, &display.name);
        }
        place(&hwnds, display.work_area_size, focus)
    } else {
        Window::from(hwnd).hide();
        None
    };
    tracing::info!("hypr: window {hwnd} -> special:{name}");
    apply
}

/// `togglespecialworkspace name`
pub fn toggle(wm: &Arc<Mutex<WindowManager>>, name: &str) {
    let name = name_of(name);
    let focused_monitor = wm.lock().focused_monitor_idx();
    let mut specials = SPECIALS.lock();
    let special = specials.named.entry(name.clone()).or_default();
    prune(special);
    special.shown = !special.shown;
    if special.shown {
        special.monitor = Some(focused_monitor);
    }
    let (shown, hwnds, monitor) = (special.shown, special.hwnds.clone(), special.monitor);
    let focus = if shown {
        hwnds.last().map(|&hwnd| specials.request_focus(&name, hwnd))
    } else {
        if specials.focus.as_ref().is_some_and(|focus| focus.name == name) {
            specials.focus = None;
        }
        None
    };
    drop(specials);
    let (display, area) = {
        let manager = wm.lock();
        let target = monitor.and_then(|index| manager.monitors().get(index));
        (target.map(|m| m.name.clone()).unwrap_or_default(), target.map(|m| m.work_area_size))
    };
    announce(&name, shown, &display);
    tracing::info!("hypr: special:{name} {} ({} windows)", if shown { "shown" } else { "hidden" }, hwnds.len());
    if let Some(focus) = focus {
        if let Some(area) = area
            && let Some(apply) = place(&hwnds, area, focus)
        {
            apply();
        }
    } else if !shown {
        for hwnd in &hwnds {
            Window::from(*hwnd).hide();
        }
    }
}

/// `movetoworkspace N` on a window that lives in a special workspace: it goes back to tiling
pub fn release(hwnd: isize) -> bool {
    let mut specials = SPECIALS.lock();
    let mut special_hwnds = SPECIAL_HWNDS.lock();
    if !special_hwnds.contains(&hwnd) {
        return false;
    }
    specials.remove_hwnd(hwnd);
    special_hwnds.remove(&hwnd);
    drop(special_hwnds);
    drop(specials);
    canvas_release(hwnd);
    let _ = winevent_listener::event_tx().send(WindowManagerEvent::Manage(Window::from(hwnd)));
    true
}

/// the special workspaces and their windows (for hyprctl workspaces / the IPC)
pub fn snapshot() -> Vec<(String, Vec<isize>, bool)> {
    SPECIALS.lock().named.iter().map(|(n, s)| (n.clone(), s.hwnds.clone(), s.shown)).collect()
}

// ---------------------------------------------------------------- the infinite canvas (milestone 7)
// `movetocanvas` takes the active window out of tiling (like a special workspace) and marks it with the window property
// "AetherCanvas"; InfiniteDesk, started with --aether, moves only marked windows. `canvas` goes there: the focused monitor
// switches to an empty workspace, the canvas windows appear where InfiniteDesk left them, and InfiniteDesk's keys work
// while the named event Local\AetherCanvasShown is set. `canvas` again (or any `workspace`) goes back.

struct Canvas {
    hwnds: Vec<isize>,
    shown: bool,
    back: Option<usize>,
    /// (monitor, workspace) the canvas is shown on
    at: Option<(usize, usize)>,
    visit: u64,
    event: isize,
    desk: Option<std::process::Child>,
}

static CANVAS_WM: std::sync::OnceLock<Arc<Mutex<WindowManager>>> = std::sync::OnceLock::new();
// Serialize the two dispatch paths through publication and slide preparation.
// WM observers can still read CANVAS during a workspace command.
static CANVAS_TRANSITION: Mutex<()> = Mutex::new(());

// A reveal never hides, moves or switches out a canvas or a shown scratchpad.
pub(crate) fn overlays_monitor(index: usize, hmonitor: isize) -> bool {
    if CANVAS.lock().at.is_some_and(|(monitor, _)| monitor == index) {
        return true;
    }
    SPECIALS.lock().named.values().any(|special| {
        special.shown && special.hwnds.iter().any(|&hwnd| {
            WindowsApi::is_window(hwnd) && WindowsApi::monitor_from_window(hwnd) == hmonitor
        })
    })
}

/// the shown workspace changed (any way: keys, the bar, komorebic): leaving the canvas workspace hides the canvas
pub fn canvas_workspace_shown(monitor: usize, workspace: usize) {
    // This observer runs with WM held. Capture the visit, but never wait for
    // CANVAS_TRANSITION here: the transition owner may be waiting for WM.
    let visit = {
        let canvas = CANVAS.lock();
        (canvas.shown && canvas.at.is_some_and(|(m, w)| m == monitor && w != workspace))
            .then_some(canvas.visit)
    };
    if let Some(visit) = visit && let Some(wm) = CANVAS_WM.get() {
        let wm = wm.clone();
        std::thread::spawn(move || {
            let _transition = CANVAS_TRANSITION.lock();
            canvas_leave_inner(&wm, false, Some(visit));
        });
    }
}

static CANVAS: LazyLock<Mutex<Canvas>> =
    LazyLock::new(|| Mutex::new(Canvas { hwnds: vec![], shown: false, back: None, at: None, visit: 0, event: 0, desk: None }));

fn mark(hwnd: isize, on: bool) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::RemovePropW;
    use windows::Win32::UI::WindowsAndMessaging::SetPropW;
    use windows::core::w;
    unsafe {
        if on {
            let _ = SetPropW(HWND(hwnd as _), w!("AetherCanvas"), Some(HANDLE(1 as _)));
        } else {
            let _ = RemovePropW(HWND(hwnd as _), w!("AetherCanvas"));
        }
    }
}

fn signal(canvas: &mut Canvas, shown: bool) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Threading::CreateEventW;
    use windows::Win32::System::Threading::ResetEvent;
    use windows::Win32::System::Threading::SetEvent;
    use windows::core::w;
    unsafe {
        if canvas.event == 0
            && let Ok(h) = CreateEventW(None, true, false, w!("Local\\AetherCanvasShown"))
        {
            canvas.event = h.0 as isize;
        }
        if canvas.event != 0 {
            let h = HANDLE(canvas.event as _);
            let _ = if shown { SetEvent(h) } else { ResetEvent(h) };
        }
    }
}

/// InfiniteDesk --aether (shipped in Aether next to the shell: CAELESTIA_PACKAGE_DIR\infinitedesk)
fn ensure_desk(canvas: &mut Canvas) {
    if let Some(child) = canvas.desk.as_mut()
        && matches!(child.try_wait(), Ok(None))
    {
        return;
    }
    let Ok(dir) = std::env::var("CAELESTIA_PACKAGE_DIR") else {
        tracing::warn!("hypr: canvas: CAELESTIA_PACKAGE_DIR is not set, InfiniteDesk not started");
        return;
    };
    let exe = std::path::Path::new(&dir).join("infinitedesk").join("InfiniteDesk.exe");
    match std::process::Command::new(&exe).arg("--aether").spawn() {
        Ok(child) => canvas.desk = Some(child),
        Err(error) => tracing::warn!("hypr: canvas: cannot start {}: {error}", exe.display()),
    }
}

static SLIDE_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// where each canvas window really sits while a slide moves it - a slide started mid-slide knows its home
static SLIDE_HOME: LazyLock<Mutex<std::collections::HashMap<isize, (Rect, u64)>>> =
    LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

/// slides windows by the focused monitor's width (or height for vertical workspace animations) like the workspace
/// switch komorebi animates at the same time: `into` = they come in, otherwise they go out and are hidden (then put
/// back where they were, still hidden, so the next show starts from InfiniteDesk's positions).
/// A slide started while another one runs (Alt+C pressed quickly) takes over from where the windows are right now
/// and does the rest of the way faster - nothing waits for the old one or jumps back to its start.
fn slide(wm: &Arc<Mutex<WindowManager>>, hwnds: Vec<isize>, into: bool, forward: bool) {
    use std::sync::atomic::Ordering as O;

    use crate::animation::workspace::WorkspaceAnimationKind as K;
    let config = crate::animation::workspace::config();
    let duration = config.duration.unwrap_or(350).clamp(80, 1000);
    let vertical = matches!(config.kind, Some(K::SlideVertical) | Some(K::SlideFadeVertical));
    let Some(area) = focused_work_area(wm) else { return };
    let span = if vertical { area.bottom } else { area.right } + 40;
    // forward (to a higher workspace index): the old view leaves to the left / top, the new one comes from the right / bottom
    let sign = if forward { -1 } else { 1 };
    let canvas = CANVAS.lock();
    if canvas.shown != into {
        return; // an older request reached preparation after the scene changed
    }
    let generation = SLIDE_GEN.fetch_add(1, O::SeqCst) + 1;
    let mut homes = SLIDE_HOME.lock();
    // (window, its home, its displacement now - None while it is hidden / parked)
    let rects: Vec<(isize, Rect, Option<i32>)> = hwnds
        .iter()
        .filter(|h| canvas.hwnds.contains(h))
        .filter_map(|h| {
            let now = WindowsApi::window_rect(*h).ok()?;
            let home = match homes.get(h) {
                Some((rect, _)) => *rect,
                None => {
                    let mut r = now;
                    // parked off-screen (no Explorer to cloak with): its real place is the one it goes back to
                    if let Some((x, y)) = crate::park::original(*h) {
                        r.left = x;
                        r.top = y;
                    }
                    r
                }
            };
            homes.insert(*h, (home, generation));
            let shown = !crate::park::is_parked(*h) && now.left > -20000 && !crate::HIDDEN_HWNDS.lock().contains(h);
            let current = shown.then(|| if vertical { now.top - home.top } else { now.left - home.left });
            Some((*h, home, current))
        })
        .collect();
    drop(homes);
    drop(canvas);
    let taking_over = rects.iter().any(|(_, _, c)| c.is_some_and(|d| d != 0));
    let duration = if taking_over { (duration * 6 / 10).max(80) } else { duration };
    let to = if into { 0 } else { sign * span };

    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let from_of = |current: Option<i32>| current.unwrap_or(if into { -sign * span } else { 0 });
        let place = |h: isize, home: &Rect, d: i32| {
            let moved = if vertical { Rect { top: home.top + d, ..*home } } else { Rect { left: home.left + d, ..*home } };
            let _ = WindowsApi::position_window_without_waiting(h, &moved, false);
        };
        // Pin each geometry admission to its canvas membership, not just the
        // loop's last observed global clock. Release revokes under this lock
        // before the HWND can enter ordinary tiling again.
        let owns = |canvas: &Canvas, h| {
            canvas.shown == into
                && canvas.hwnds.contains(&h)
                && SLIDE_GEN.load(O::SeqCst) == generation
                && SLIDE_HOME
                    .lock()
                    .get(&h)
                    .is_some_and(|(_, owner)| *owner == generation)
        };
        if into {
            for (h, home, current) in &rects {
                let canvas = CANVAS.lock();
                if current.is_none() && owns(&canvas, *h) {
                    crate::park::forget(*h);
                    place(*h, home, from_of(None));
                    Window::from(*h).restore_with_mode(true, false);
                }
            }
        }
        loop {
            if SLIDE_GEN.load(O::SeqCst) != generation {
                return; // a newer slide has these windows now
            }
            let t = (start.elapsed().as_millis() as f64 / duration as f64).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3); // ease out cubic
            for (h, home, current) in &rects {
                let canvas = CANVAS.lock();
                if owns(&canvas, *h) {
                    let from = from_of(*current);
                    place(*h, home, from + ((to - from) as f64 * e) as i32);
                }
            }
            if t >= 1.0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(7));
        }
        if SLIDE_GEN.load(O::SeqCst) != generation {
            return;
        }
        if !into {
            for (h, home, _) in &rects {
                let canvas = CANVAS.lock();
                if owns(&canvas, *h) {
                    Window::from(*h).hide_with_mode(true, false);
                    if crate::park::is_parked(*h) {
                        crate::park::set_original(*h, home.left, home.top);
                    } else {
                        let _ = WindowsApi::position_window_without_waiting(*h, home, false);
                    }
                }
            }
        } else if let Some((last, _, _)) = rects.last() {
            if owns(&CANVAS.lock(), *last) {
                let _ = WindowsApi::raise_and_focus_window(*last);
            }
        }
        let mut homes = SLIDE_HOME.lock();
        for (h, _, _) in &rects {
            if homes.get(h).is_some_and(|(_, owner)| *owner == generation) {
                homes.remove(h);
            }
        }
    });
}

/// `movetocanvas`: the active window goes onto the canvas
pub fn canvas_push(wm: &Arc<Mutex<WindowManager>>) {
    let Ok(hwnd) = WindowsApi::foreground_window() else { return };
    SPECIALS.lock().remove_hwnd(hwnd);
    SPECIAL_HWNDS.lock().insert(hwnd);
    untile(&mut wm.lock(), hwnd);
    mark(hwnd, true);
    let mut canvas = CANVAS.lock();
    let was_member = canvas.hwnds.contains(&hwnd);
    canvas.hwnds.retain(|h| *h != hwnd && WindowsApi::is_window(*h));
    let active_slide = {
        let mut homes = SLIDE_HOME.lock();
        if was_member {
            let generation = SLIDE_GEN.load(std::sync::atomic::Ordering::SeqCst);
            homes.get(&hwnd).is_some_and(|(_, owner)| *owner == generation)
        } else {
            homes.remove(&hwnd);
            false
        }
    };
    canvas.hwnds.push(hwnd);
    ensure_desk(&mut canvas);
    // Re-pushing an existing outgoing member must not park it mid-slide. Its
    // current slide owns the final hide and restores the authoritative home.
    if !canvas.shown && !active_slide {
        Window::from(hwnd).hide();
    }
    tracing::info!("hypr: window {hwnd} -> canvas");
}

/// `canvas`: go to the canvas, or back to the workspace you came from
pub fn canvas_toggle(wm: &Arc<Mutex<WindowManager>>) {
    let _transition = CANVAS_TRANSITION.lock();
    let shown = CANVAS.lock().shown;
    if shown {
        canvas_leave_inner(wm, true, None);
        return;
    }
    let mut manager = wm.lock();
    if manager.is_paused { return; }
    let monitor_idx = manager.focused_monitor_idx();
    let Some(monitor) = manager.focused_monitor() else { return };
    let current = monitor.focused_workspace_idx();
    let workspaces = monitor.workspaces();
    let empty = if super::numbered_workspaces() {
        let Some(slot) = (0..=workspaces.len().min(super::ipc::IDS_PER_MONITOR))
            .find(|&slot| monitor.numbered_temporary_workspace_available(monitor_idx, slot))
        else {
            tracing::warn!("hypr: canvas not shown: no available numbered workspace on monitor {monitor_idx}");
            return;
        };
        slot
    } else {
        workspaces
            .iter()
            .enumerate()
            .find(|(i, w)| *i != current && w.containers().is_empty() && w.floating_windows().is_empty() && w.monocle_container.is_none())
            .map(|(i, _)| i)
            .unwrap_or(workspaces.len())
    };
    let command = crate::core::SocketMessage::FocusMonitorWorkspaceNumber(monitor_idx, empty);
    if let Err(error) = manager.process_command(command, std::io::sink()) {
        tracing::warn!(%error, "hypr: canvas not shown: workspace selection failed");
        return;
    }
    if manager.focused_monitor_idx() != monitor_idx
        || manager.focused_monitor().map(|monitor| monitor.focused_workspace_idx()) != Some(empty)
    {
        tracing::warn!("hypr: canvas not shown: workspace selection was not applied");
        return;
    }
    let _ = CANVAS_WM.set(wm.clone());
    let mut canvas = CANVAS.lock();
    canvas.hwnds.retain(|h| WindowsApi::is_window(*h));
    canvas.back = Some(current);
    canvas.at = Some((monitor_idx, empty));
    canvas.visit = canvas.visit.wrapping_add(1);
    canvas.shown = true;
    ensure_desk(&mut canvas);
    signal(&mut canvas, true);
    let hwnds = canvas.hwnds.clone();
    drop(canvas);
    drop(manager);
    slide(wm, hwnds.clone(), true, empty > current);
    canvas_announce(wm);
    tracing::info!("hypr: canvas shown ({} windows, came from workspace index {current})", hwnds.len());
}

/// hides the canvas; `go_back` = return to the workspace the canvas was entered from
pub fn canvas_leave(wm: &Arc<Mutex<WindowManager>>, go_back: bool) {
    let _transition = CANVAS_TRANSITION.lock();
    canvas_leave_inner(wm, go_back, None);
}

fn canvas_leave_inner(wm: &Arc<Mutex<WindowManager>>, go_back: bool, visit: Option<u64>) {
    let (back, hwnds) = {
        let mut canvas = CANVAS.lock();
        let Some(departure) = take_canvas_departure(&mut canvas, visit) else { return };
        signal(&mut canvas, false);
        departure
    };
    finish_canvas_leave(wm, go_back, back, hwnds);
}

fn take_canvas_departure(canvas: &mut Canvas, visit: Option<u64>) -> Option<(Option<usize>, Vec<isize>)> {
    if !canvas.shown || visit.is_some_and(|visit| visit != canvas.visit) {
        return None;
    }
    canvas.shown = false;
    canvas.at = None;
    Some((canvas.back.take(), canvas.hwnds.clone()))
}

fn finish_canvas_leave(wm: &Arc<Mutex<WindowManager>>, go_back: bool, back: Option<usize>, hwnds: Vec<isize>) {
    let here = wm.lock().focused_monitor().map(|m| m.focused_workspace_idx()).unwrap_or(0);
    let forward = back.map(|b| b > here).unwrap_or(true);
    slide(wm, hwnds, false, forward);
    canvas_announce(wm);
    if go_back && let Some(index) = back {
        let _ = crate::process_command::run_command(wm, crate::core::SocketMessage::FocusWorkspaceNumber(index));
    }
    tracing::info!("hypr: canvas hidden");
}

/// tells the shells (IPC) that the canvas came or went: its windows are listed on the canvas workspace while shown
fn canvas_announce(wm: &Arc<Mutex<WindowManager>>) {
    super::ipc::announce_canvas(wm);
}

/// Validate the absolute route before clearing Canvas state. The native signal,
/// slide and publication do not hold the window manager lock.
pub(super) fn canvas_leave_for_workspace<T>(
    wm: &Arc<Mutex<WindowManager>>,
    admit: impl FnOnce(&WindowManager) -> Option<T>,
) -> Option<T> {
    let _transition = CANVAS_TRANSITION.try_lock_for(std::time::Duration::from_secs(1))?;
    let manager = wm.try_lock_for(std::time::Duration::from_secs(1))?;
    let target = admit(&manager)?;
    let mut canvas = CANVAS.lock();
    let departure = take_canvas_departure(&mut canvas, None);
    drop(manager);
    if let Some((back, hwnds)) = departure {
        signal(&mut canvas, false);
        drop(canvas);
        finish_canvas_leave(wm, false, back, hwnds);
    }
    Some(target)
}

fn canvas_release(hwnd: isize) {
    let mut canvas = CANVAS.lock();
    if let Some(pos) = canvas.hwnds.iter().position(|h| *h == hwnd) {
        canvas.hwnds.remove(pos);
        SLIDE_HOME.lock().remove(&hwnd);
        mark(hwnd, false);
    }
}

/// at start: windows still marked as canvas windows from before a restart (the canvas list lives in memory) come
/// back onto the canvas - hidden, not tiled - instead of being lost off-screen or tiled by surprise
pub(super) fn canvas_adopt_marked(mut enqueue: impl FnMut(WindowManagerEvent)) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
    use windows::Win32::UI::WindowsAndMessaging::GetPropW;
    use windows::core::BOOL;
    use windows::core::w;
    unsafe extern "system" fn found(hwnd: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<isize>) };
        if !unsafe { GetPropW(hwnd, w!("AetherCanvas")) }.0.is_null() {
            list.push(hwnd.0 as isize);
        }
        BOOL(1)
    }
    let mut marked: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(found), LPARAM(&mut marked as *mut Vec<isize> as isize));
    }
    if marked.is_empty() {
        return;
    }
    let mut canvas = CANVAS.lock();
    for hwnd in &marked {
        SPECIAL_HWNDS.lock().insert(*hwnd);
        if !canvas.hwnds.contains(hwnd) {
            canvas.hwnds.push(*hwnd);
        }
        enqueue(WindowManagerEvent::Unmanage(Window::from(*hwnd)));
        Window::from(*hwnd).hide();
    }
    tracing::info!("hypr: {} window(s) back on the canvas after a restart", marked.len());
}

/// the canvas windows and where the canvas is shown (monitor, workspace), None while hidden (for the IPC)
pub fn canvas_snapshot() -> (Vec<isize>, Option<(usize, usize)>) {
    let canvas = CANVAS.lock();
    (canvas.hwnds.clone(), if canvas.shown { canvas.at } else { None })
}

/// Hold the canvas publication stable during a WM-owned admission decision.
/// The callback must not enter canvas/WM routing; callers already own the WM lock.
pub(super) fn with_canvas_selection<T>(apply: impl FnOnce(Option<(usize, usize)>) -> T) -> T {
    let canvas = CANVAS.lock();
    apply(if canvas.shown { canvas.at } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name_of("magic"), "magic");
        assert_eq!(name_of("special:magic"), "magic");
        assert_eq!(name_of("specialnotes"), "specialnotes");   // a name that merely starts with "special"
        assert_eq!(name_of("special"), "special");
        assert_eq!(name_of(""), "special");
        assert_eq!(name_of("special"), "special");
    }
}
