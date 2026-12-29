// The native boundary records HWND identity/visibility and window methods. The
// WinEvent mapping, consumer gates, reconciliation and keyboard hook are real.
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, MutexGuard};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
extern crate self as tracing;
extern crate self as color_eyre;
macro_rules! debug { ($($tt:tt)*) => {}; }
macro_rules! info { ($($tt:tt)*) => {}; }
macro_rules! trace { ($($tt:tt)*) => {}; }
macro_rules! eyre_error { ($($tt:tt)*) => { () }; }
pub(crate) use {debug, eyre_error, info, trace};
mod eyre { pub(crate) use crate::eyre_error as eyre; pub(crate) type Result<T> = crate::Result<T>; }
mod window_manager_event { pub(crate) use super::WindowManagerEvent; }

type Result<T> = std::result::Result<T, ()>;
type ResolvedObservation = (WindowManagerEvent, Option<(u32, u32)>, bool);
mod desktop_reveal { /* REVEAL */ }
/* FOREGROUND */
/* PREDECESSOR */
/* LANE */
/* OBSERVATION */
const WAIT: std::time::Duration = std::time::Duration::from_secs(2);
struct Shared<T>(std::sync::Mutex<T>);
impl<T> Shared<T> {
    const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
    fn with_borrow<R>(&self, f: impl FnOnce(&T) -> R) -> R { f(&self.0.lock().unwrap()) }
    fn with_borrow_mut<R>(&self, f: impl FnOnce(&mut T) -> R) -> R { f(&mut self.0.lock().unwrap()) }
    fn get(&self) -> T where T: Copy { self.with_borrow(|v| *v) }
    fn set(&self, value: T) { self.with_borrow_mut(|v| *v = value); }
    fn take(&self) -> T where T: Default { self.with_borrow_mut(std::mem::take) }
}
static OWNER: Shared<(u32, u32)> = Shared::new((10, 11));
static OWNER_OVERRIDES: LazyLock<Shared<HashMap<isize, (u32, u32)>>> = LazyLock::new(|| Shared::new(Default::default()));
struct FixtureMutex<T>(std::sync::Mutex<T>);
impl<T> FixtureMutex<T> {
    const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
    fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
}
static OBJECT_NAME_CHANGE_ON_LAUNCH: FixtureMutex<bool> = FixtureMutex::new(true);
struct TitleIgnore;
impl TitleIgnore { fn is_match(&self, _: &str) -> bool { false } }
static OBJECT_NAME_CHANGE_TITLE_IGNORE_LIST: FixtureMutex<Vec<TitleIgnore>> = FixtureMutex::new(Vec::new());
static REGEX_IDENTIFIERS: FixtureMutex<()> = FixtureMutex::new(());
fn should_act(_: &str, _: &str, _: &str, _: &str, rule: &bool, _: &()) -> Option<()> {
    (*rule).then_some(())
}
static FG: Shared<isize> = Shared::new(17);
static FG_SCRIPT: LazyLock<Shared<std::collections::VecDeque<isize>>> = LazyLock::new(|| Shared::new(Default::default()));
static ICONIC: Shared<isize> = Shared::new(0);

fn script_foreground_reads(first: isize, last: isize) {
    FG_SCRIPT.with_borrow_mut(|script| {
        assert!(script.is_empty());
        script.extend([first, last]);
    });
}
static HIDDEN: LazyLock<Shared<HashSet<isize>>> = LazyLock::new(|| Shared::new(HashSet::new()));
static HIDES: Shared<Vec<(isize, (u32, u32))>> = Shared::new(Vec::new());
static STARTUP: Shared<isize> = Shared::new(0);
static LIVE_CLOSE: Shared<isize> = Shared::new(0);
static ANIMATION: AtomicBool = AtomicBool::new(false);
static CLOSE_REQUESTS: Shared<Vec<isize>> = Shared::new(Vec::new());
static QUEUE: LazyLock<(std::sync::mpsc::SyncSender<WindowManagerEvent>, Shared<std::sync::mpsc::Receiver<WindowManagerEvent>>)> = LazyLock::new(|| {
    let (send, receive) = std::sync::mpsc::sync_channel(20);
    (send, Shared::new(receive))
});
mod winevent_listener {
    pub fn event_tx() -> std::sync::mpsc::SyncSender<super::WindowManagerEvent> { super::QUEUE.0.clone() }
    pub fn event_rx() {}
}
mod animation { pub mod workspace {
    pub fn window_closing(_: isize) {}
    pub fn is_closing(_: isize) -> bool { super::super::ANIMATION.load(std::sync::atomic::Ordering::Acquire) }
} }
thread_local! {
    static SPECIAL: Cell<isize> = const { Cell::new(0) };
    static DETACH_CUSTODY: RefCell<HashMap<isize, (u32,u32)>> = RefCell::new(HashMap::new());
    static DETACH_RELEASES: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    static NOTICES: RefCell<Vec<WindowManagerEvent>> = const { RefCell::new(Vec::new()) };
    static MATCHED: RefCell<Vec<Bind>> = const { RefCell::new(Vec::new()) };
    static DELIVERED: Cell<usize> = const { Cell::new(0) };
}
#[derive(Debug, Copy, Clone, PartialEq)]
struct Window { hwnd: isize }
impl Window {
    fn hwnd(self) -> isize { self.hwnd }
    fn is_visible(self) -> bool { WindowsApi::is_window_visible(self.hwnd) }
    fn is_miminized(self) -> bool { false }
    fn is_cloaked(self) -> Result<bool> { Ok(false) }
    fn has_desktop_visibility(self) -> bool { DETACH_CUSTODY.with_borrow(|m| m.get(&self.hwnd) == Some(&OWNER.get())) }
    fn release_desktop_unmanaged(self, owner: (u32,u32)) {
        assert_eq!(owner, OWNER.get());
        assert!(self.has_desktop_visibility());
        DETACH_RELEASES.with_borrow_mut(|v| v.push(self.hwnd));
    }
    fn class(self) -> Result<&'static str> { Ok("App") }
    fn title(self) -> Result<&'static str> { Ok("title") }
    fn exe(self) -> Result<&'static str> { Ok("app.exe") }
    fn path(self) -> Result<&'static str> { Ok("app.exe") }
    fn closes_at_app_start(self) -> bool { self.hwnd == STARTUP.get() }
    fn hide_stale_show(self, owner: (u32, u32)) {
        WindowsApi::reserve_visibility(self.hwnd, Some(owner), false, /* STALE_REPAIR_ARG */ move |/* VISIBILITY_CALLBACK_ARG */| self.native_hide())();
    }
    fn native_hide(self) {
        if HIDDEN.with_borrow_mut(|hidden| hidden.insert(self.hwnd)) {
            HIDES.with_borrow_mut(|hides| hides.push((self.hwnd, OWNER.get())));
            if FG.get() == self.hwnd { FG.set(17); } // native fallback removes later corroboration
        }
    }
    fn hide(self) { self.native_hide(); }
    fn restore(self) { HIDDEN.with_borrow_mut(|hidden| hidden.remove(&self.hwnd)); }
    fn focus(self, _: bool) -> Result<()> { Ok(()) }
    /* CLOSE */
}
impl From<isize> for Window { fn from(hwnd: isize) -> Self { Self { hwnd } } }
const GA_ROOT: i32 = 2;
unsafe fn GetAncestor(hwnd: isize, _: i32) -> isize { if hwnd == 73 { 72 } else { hwnd } }
struct WindowsApi;
impl WindowsApi {
    fn foreground_window() -> Result<isize> {
        if let Some(hwnd) = FG_SCRIPT.with_borrow_mut(|script| script.pop_front()) {
            FG.set(hwnd);
        }
        Ok(FG.get())
    }
    fn is_window_visible(hwnd: isize) -> bool { hwnd != 0 && !HIDDEN.with_borrow(|h| h.contains(&hwnd)) }
    fn window_thread_process_id(hwnd: isize) -> (u32, u32) {
        OWNER_OVERRIDES.with_borrow(|owners| owners.get(&hwnd).copied()).unwrap_or_else(|| OWNER.get())
    }
    fn is_window(hwnd: isize) -> bool { hwnd != 0 && hwnd == LIVE_CLOSE.get() }
    fn is_iconic(hwnd: isize) -> bool { ICONIC.get() == hwnd }
    fn close_window(hwnd: isize) -> Result<()> { CLOSE_REQUESTS.with_borrow_mut(|requests| requests.push(hwnd)); Ok(()) }
    /* PRESENTATION_API */
}
struct DPI_AWARENESS_CONTEXT(*mut ());
unsafe fn GetThreadDpiAwarenessContext() -> DPI_AWARENESS_CONTEXT { DPI_AWARENESS_CONTEXT(std::ptr::null_mut()) }
unsafe fn SetThreadDpiAwarenessContext(ctx: DPI_AWARENESS_CONTEXT) -> DPI_AWARENESS_CONTEXT { ctx }
/* NATIVE_PLACEMENT */
#[derive(Clone, Copy, Debug, PartialEq)]
enum WinEvent { ObjectShow, ObjectNameChange, SystemMinimizeEnd, ObjectUncloaked, SystemForeground, ObjectFocus }
#[derive(Clone, Copy, Debug, PartialEq)]
enum WindowManagerEvent {
    Show(WinEvent, Window), DesktopPassiveShow(Window, (u32, u32)),
    TopLevelObservation(WinEvent, Window, (u32, u32), u64), Manage(Window), Unmanage(Window), UnmanageExplicit(Window, (u32,u32)),
    Uncloak(WinEvent, Window), FocusChange(WinEvent, Window), MoveResizeEnd(WinEvent, Window), Destroy(WinEvent, Window),
    TitleUpdate(WinEvent, Window),
}
impl WindowManagerEvent {
    fn map(winevent: WinEvent, window: Window) -> Option<Self> {
        match winevent {
            /* SHOW_MAPPING */
        }
    }
    fn hwnd(self) -> isize {
        match self { Self::Show(_, w) | Self::FocusChange(_, w) | Self::TitleUpdate(_, w) => w.hwnd, _ => 0 }
    }
    /* SUBSCRIBER_MAP */
}
enum NotificationEvent { WindowManager(WindowManagerEvent) }
struct State;
impl From<&()> for State { fn from(_: &()) -> Self { Self } }
struct Notification { event: NotificationEvent, state: State }
fn notify_subscribers(note: Notification, _: bool) -> Result<()> {
    let NotificationEvent::WindowManager(event) = note.event;
    NOTICES.with_borrow_mut(|events| events.push(event));
    Ok(())
}
mod border_manager { pub fn send_notification(_: Option<isize>) {} }
mod transparency_manager { pub fn send_notification() {} }
mod stackbar_manager { pub fn send_notification() {} }
mod window_manager { pub fn workspace_focused_recently() -> bool { false } }
thread_local! {
    static LAUNCHER_STARTUP: Cell<isize> = const { Cell::new(0) };
    static CONTINUED_FOCUS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}
mod hypr {
    pub mod special { pub fn is_special(hwnd: isize) -> bool { crate::SPECIAL.get() == hwnd } }
    pub mod launch_workspace {
        pub fn owns_initial_placement(_: &crate::WindowManager, hwnd: isize) -> bool {
            crate::LAUNCHER_STARTUP.get() == hwnd
        }
        pub fn existing_workspace_placement(_: &crate::WindowManager, _: isize) -> Option<((usize, usize), (u32, u32))> {
            None // This fixture owns presentation, not the separate released process grant.
        }
    }
}
fn current_virtual_desktop() -> Option<Vec<u8>> { Some(vec![1]) }
#[derive(Default)]
struct Container { windows: Vec<Window>, focused: usize }
impl Container {
    fn contains_window(&self, hwnd: isize) -> bool { self.idx_for_window(hwnd).is_some() }
    fn windows(&self) -> &[Window] { &self.windows }
    fn idx_for_window(&self, hwnd: isize) -> Option<usize> { self.windows.iter().position(|w| w.hwnd == hwnd) }
    fn focused_window(&self) -> Option<&Window> { self.windows.get(self.focused) }
    fn focus_window(&mut self, idx: usize) { self.focused = idx; }
    fn restore(&self) { if let Some(window) = self.focused_window() { window.restore(); } }
}
#[derive(Default)]
enum WorkspaceLayer { #[default] Tiling, Floating }
#[derive(Default)]
struct Workspace {
    containers: Vec<Container>, floating: Vec<Window>, monocle_container: Option<Container>,
    maximized_window: Option<Window>, layer: WorkspaceLayer,
}
impl Workspace {
    fn remove_window(&mut self, hwnd: isize) -> Result<()> {
        for container in &mut self.containers { container.windows.retain(|w| w.hwnd != hwnd); }
        self.floating.retain(|w| w.hwnd != hwnd);
        Ok(())
    }
    fn remove_desktop_hidden_window(&mut self, hwnd: isize) -> Result<()> { self.remove_window(hwnd) }
    /* MONOCLE_POLICY */
    fn contains_window(&self, hwnd: isize) -> bool {
        self.container_idx_for_window(hwnd).is_some() || self.floating.iter().any(|w| w.hwnd == hwnd)
            || self.monocle_container.as_ref().is_some_and(|c| c.contains_window(hwnd))
            || self.maximized_window.is_some_and(|w| w.hwnd == hwnd)
    }
    fn container_idx_for_window(&self, hwnd: isize) -> Option<usize> { self.containers.iter().position(|c| c.contains_window(hwnd)) }
    fn containers(&self) -> &[Container] { &self.containers }
    fn containers_mut(&mut self) -> &mut [Container] { &mut self.containers }
    fn floating_windows(&self) -> &[Window] { &self.floating }
    fn floating_windows_mut(&mut self) -> &mut [Window] { &mut self.floating }
    fn reintegrate_monocle_container(&mut self) -> Result<()> { self.monocle_container = None; Ok(()) }
    fn focus_container_by_window(&mut self, hwnd: isize) -> Result<()> {
        let idx = self.container_idx_for_window(hwnd).ok_or(())?;
        let container = &mut self.containers[idx];
        container.focused = container.idx_for_window(hwnd).ok_or(())?;
        Ok(())
    }
}
struct Reveal;
impl Reveal {
    fn is_active(&self) -> bool { self.visit_id().is_some() }
    fn visit_id(&self) -> Option<std::num::NonZeroU64> { None }
    fn unchanged_input(&self, _: u64) -> bool { false }
}
struct Monitor { workspaces: Vec<Workspace>, selected: usize, last_focused_workspace: Option<usize>, desktop_reveal: Reveal }
impl Monitor {
    fn workspaces(&self) -> &[Workspace] { &self.workspaces }
    fn focused_workspace_idx(&self) -> usize { self.selected }
    fn focused_workspace_mut(&mut self) -> Option<&mut Workspace> { self.workspaces.get_mut(self.selected) }
    fn focused_workspace(&self) -> Option<&Workspace> { self.workspaces.get(self.selected) }
    fn focus_workspace(&mut self, index: usize) -> Result<()> {
        if index != self.selected { desktop_reveal::route_changed(); }
        self.selected = index;
        Ok(())
    }
    fn load_focused_workspace(&mut self, _: bool) -> Result<()> {
        for container in &self.workspaces[self.selected].containers { container.restore(); }
        Ok(())
    }
    fn update_focused_workspace(&self, _: Option<()>) -> Result<()> { Ok(()) }
}
fn record_foreground(_: isize) {}
fn clicked_monitor_surface(_: Window) -> bool { false }
fn closed_window_had_focus(_: isize) -> bool { false }
struct WindowManager {
    follow_ups: (), has_pending_raise_op: bool,
    monitor: usize, monitors: Vec<Monitor>, desktop_presentation_owners: Option<HashMap<isize, (u32,u32)>>,
    virtual_desktop_id: Option<Vec<u8>>, known_hwnds: HashMap<isize, (usize,usize)>,
    already_moved_window_handles: Mutex<HashSet<isize>>,
    mouse_follows_focus: bool, work_area_offset: Option<()>, admissions: Vec<isize>, unmanages: Vec<isize>,
    command_listener: Listener,
}
#[derive(Clone, Copy)]
struct Listener;
impl Listener { fn try_clone(self) -> Result<Self> { Ok(self) } }
struct StaticConfig;
impl StaticConfig {
    fn preload(_: &std::path::PathBuf, _: (), _: Option<Listener>) -> Result<WindowManager> { Ok(new_model(false)) }
    fn reload(_: &std::path::PathBuf, _: &mut WindowManager) -> Result<()> { Ok(()) }
}
impl AsRef<()> for WindowManager { fn as_ref(&self) -> &() { &() } }
impl WindowManager {
    fn monitor_idx_from_current_pos(&self) -> Option<usize> { Some(1) }
    fn focused_workspace_for_monitor_idx_mut(&mut self, idx: usize) -> Result<&mut Workspace> {
        self.monitors[idx].focused_workspace_mut().ok_or(())
    }
    fn update_focused_workspace_by_monitor_idx(&mut self, idx: usize) -> Result<()> {
        self.monitors[idx].update_focused_workspace(self.work_area_offset)
    }
    fn focus_after_close(&mut self, _: usize) -> Result<()> { unreachable!() }
    fn desktop_foreground_app(hwnd: isize) -> bool { hwnd > 0 }
    fn monitor_idx_from_window(&self, window: Window) -> Option<usize> { (window.hwnd != 17).then_some(1) }
    fn focused_monitor_idx(&self) -> usize { self.monitor }
    fn monitors(&self) -> &[Monitor] { &self.monitors }
    fn focused_monitor(&self) -> Option<&Monitor> { self.monitors.get(self.monitor) }
    fn focused_monitor_mut(&mut self) -> Option<&mut Monitor> { self.monitors.get_mut(self.monitor) }
    fn focused_workspace_idx_for_monitor_idx(&self, idx: usize) -> Result<usize> { Ok(self.monitors[idx].selected) }
    fn focus_monitor(&mut self, index: usize) -> Result<()> {
        if self.monitor != index { desktop_reveal::route_changed(); }
        self.monitor = index;
        Ok(())
    }
    fn clear_desktop_reveal(&self) {}
    fn tidy_dynamic_workspaces(&self) {}
    /* PRESENTATION_REINDEX */
    fn replace_configuration_for_host(&mut self, config: &std::path::PathBuf) -> Result<()> {
        /* REPLACE_CONFIGURATION */
        Ok(())
    }
    fn init(&mut self) -> Result<()> {
        // New config discovers the current native windows, not the old model.
        self.monitors[1].workspaces[2].containers[0].windows.extend([Window::from(72), Window::from(75)]);
        Ok(())
    }
    fn restore_all_windows(&mut self, _: bool) -> Result<()> { Ok(()) }
    fn focused_window(&self) -> Result<Window> { Err(()) }
    fn focused_workspace(&self) -> Result<&Workspace> { self.focused_monitor().and_then(Monitor::focused_workspace).ok_or(()) }
    fn focused_workspace_mut(&mut self) -> Result<&mut Workspace> { self.focused_monitor_mut().and_then(Monitor::focused_workspace_mut).ok_or(()) }
    fn update_focused_workspace(&mut self, _: bool, _: bool) -> Result<()> { Ok(()) }
    fn consume(&mut self, event: WindowManagerEvent) -> Result<()> {
        let result = self.process_event(event);
        settle(71);
        result
    }
    fn process_event(&mut self, event: WindowManagerEvent) -> Result<()> {
        /* ACTIVATION_SCOPE */
        /* DEFERRED */
        /* RESOLVE */
        /* STARTUP_CLOSE */
        /* RELEASE_ADMISSION */
        /* MONITOR_FOLLOW */
        match event {
            WindowManagerEvent::Unmanage(window) | WindowManagerEvent::UnmanageExplicit(window, _) => {
                self.remove_event_window(event, window)?;
                self.unmanages.push(window.hwnd);
            }
            WindowManagerEvent::Show(_, window) | WindowManagerEvent::Uncloak(_, window) | WindowManagerEvent::Manage(window) => {
                /* CURSOR_PLACEMENT */
                let mut needs_reconciliation = None;
                let mut proceed = true;
                /* RECONCILE */
                /* DUPLICATE_GUARD */
                if proceed {
                    self.admissions.push(window.hwnd);
                    self.focused_monitor_mut().unwrap().focused_workspace_mut().unwrap().floating.push(window);
                    if let Some(owners) = &mut self.desktop_presentation_owners { owners.insert(window.hwnd, OWNER.get()); }
                }
                notify_subscribers(Notification { event: NotificationEvent::WindowManager(event), state: State }, false)?;
            }
            WindowManagerEvent::FocusChange(_, window) => CONTINUED_FOCUS.with_borrow_mut(|v| v.push(window.hwnd)),
            _ => {}
        }
        Ok(())
    }
    /* CONSUMER_HELPERS */
    /* NEEDS */
    /* PERFORM */
}

fn setup(armed: bool, used: bool) -> WindowManager {
    desktop_reveal::set_mode(used);
    LAUNCHER_STARTUP.set(0);
    CONTINUED_FOCUS.with_borrow_mut(Vec::clear);
    OWNER.set((10, 11));
    OWNER_OVERRIDES.with_borrow_mut(HashMap::clear);
    FG.set(17);
    FG_SCRIPT.with_borrow_mut(|script| script.clear());
    ICONIC.set(0);
    SPECIAL.set(0);
    STARTUP.set(0);
    ANIMATION.store(false, Ordering::Release);
    CLOSE_REQUESTS.take();
    HIDDEN.with_borrow_mut(HashSet::clear);
    HIDES.with_borrow_mut(Vec::clear);
    NOTICES.with_borrow_mut(Vec::clear);
    DETACH_CUSTODY.with_borrow_mut(HashMap::clear);
    DETACH_RELEASES.with_borrow_mut(Vec::clear);
    new_model(armed)
}
fn new_model(armed: bool) -> WindowManager {
    let mut monitors = (0..2).map(|_| Monitor {
        workspaces: (0..3).map(|_| Workspace::default()).collect(), selected: 0,
        last_focused_workspace: None, desktop_reveal: Reveal,
    }).collect::<Vec<_>>();
    monitors[1].workspaces[2].containers.push(Container { windows: vec![Window { hwnd: 71 }], focused: 0 });
    WindowManager {
        monitor: 0, monitors, desktop_presentation_owners: armed.then(|| [(71, OWNER.get())].into_iter().collect()),
        virtual_desktop_id: None, known_hwnds: [(71, (1,2))].into_iter().collect(),
        already_moved_window_handles: Mutex(std::sync::Mutex::new(HashSet::new())),
        mouse_follows_focus: false, work_area_offset: None, admissions: vec![], unmanages: vec![], command_listener: Listener,
        follow_ups: (), has_pending_raise_op: false,
    }
}
fn observed(kind: WinEvent, hwnd: isize, child: i32, tick: u32) -> WindowManagerEvent {
    observe_top_level(WindowManagerEvent::map(kind, Window { hwnd }).unwrap(), child, tick, || u64::from(tick))
}
fn route(wm: &WindowManager) -> (usize, usize) { (wm.monitor, wm.monitors[1].selected) }
fn settle(hwnd: isize) { placement_lane::completion(hwnd).recv_timeout(WAIT).unwrap(); }

#[test]
fn fresh_session_callback_records_only_current_genuine_native_foreground() {
    let _wm = setup(false, false);
    FG.set(72);
    let WindowManagerEvent::TopLevelObservation(_, _, owner, receipt) =
        observed(WinEvent::SystemForeground, 72, 0, 1) else { panic!("no foreground observation"); };
    assert_ne!(receipt, 0, "the hook dropped genuine activation before the first Reveal");
    assert!(desktop_reveal::native_foreground_fresh(receipt, 72, owner));
    assert!(!desktop_reveal::native_foreground_fresh(receipt, 72, (11, 99)));
    desktop_reveal::set_mode(true);
    assert!(!desktop_reveal::managed_native_foreground_fresh(receipt, 72, owner),
        "enabling Reveal must not promote a queued pre-Reveal receipt");
    let WindowManagerEvent::TopLevelObservation(_, _, _, passive) =
        observed(WinEvent::SystemForeground, 71, 0, 2) else { panic!("no passive observation"); };
    assert_eq!(passive, 0);
    FG.set(71);
    let WindowManagerEvent::TopLevelObservation(_, _, _, replacement) =
        observed(WinEvent::SystemForeground, 71, 0, 3) else { panic!("no newer foreground observation"); };
    assert!(replacement > receipt);
    assert!(desktop_reveal::managed_native_foreground_fresh(replacement, 71, OWNER.get()));
    assert!(!desktop_reveal::native_foreground_fresh(receipt, 72, owner));
}

#[test]
fn managed_name_change_does_not_navigate_before_real_foreground() {
    let mut wm = setup(true, true);
    FG.set(71);
    let fg = observed(WinEvent::SystemForeground, 71, 0, 0);
    let route_before = route(&wm);
    wm.consume(observed(WinEvent::ObjectNameChange, 71, 0, 0)).unwrap();
    assert_eq!(route(&wm), route_before, "managed title change moved the route before foreground ingress");
    assert!(HIDES.take().is_empty());
    assert_eq!(NOTICES.take(), [WindowManagerEvent::TitleUpdate(WinEvent::ObjectNameChange, Window::from(71))]);
    wm.consume(fg).unwrap();
    assert_eq!(route(&wm), (1, 2), "title change must not mute corroborated native foreground");
}

#[test]
fn managed_name_change_rejects_stale_owner_but_keeps_first_launcher_admission() {
    let mut wm = setup(true, true);
    let stale = observed(WinEvent::ObjectNameChange, 71, 1, 0);
    OWNER.set((20, 22));
    wm.consume(stale).unwrap();
    assert_eq!(route(&wm), (0, 0), "stale owner name change moved the route");
    assert!(NOTICES.take().is_empty());

    LAUNCHER_STARTUP.set(72);
    wm.consume(observed(WinEvent::ObjectNameChange, 72, 0, 0)).unwrap();
    assert_eq!(route(&wm), (0, 0));
    assert_eq!(wm.admissions, [72]);
    assert!(wm.monitors[0].workspaces[0].contains_window(72));
}

#[test]
fn configuration_replacement_rebuilds_desktop_presentation_owners() {
    for enabled in [true, false] {
        let mut wm = setup(enabled, enabled);
        if let Some(owners) = &mut wm.desktop_presentation_owners { owners.insert(77, (17, 18)); }
        OWNER_OVERRIDES.with_borrow_mut(|owners| owners.extend([(71, (51, 61)), (72, (52, 62)), (75, (0, 63))]));
        wm.replace_configuration_for_host(&"fixture.json".into()).unwrap();
        let expected = enabled.then(|| HashMap::from([(71, (51, 61)), (72, (52, 62)), (75, (0, 0))]));
        assert_eq!(wm.desktop_presentation_owners, expected, "config swap dropped tracking or copied stale/invalid owners");
        if enabled {
            wm.consume(observed(WinEvent::ObjectShow, 71, 0, 0)).unwrap();
            assert_eq!(route(&wm), (0, 0));
            assert!(!WindowsApi::is_window_visible(71));
            OWNER_OVERRIDES.with_borrow_mut(|owners| owners.insert(75, (55, 65)));
            wm.update_known_hwnds();
            NOTICES.take();
            wm.consume(observed(WinEvent::ObjectNameChange, 75, 0, 0)).unwrap();
            assert_eq!(route(&wm), (0, 0));
            assert!(NOTICES.take().is_empty(), "reindex certified an unverified member's reuse");
        }
    }
}

#[cfg(repair_foreground_probe)]
#[test]
fn unsettled_foreground_pair_never_hides_last_sample_before_ingress() {
    // C may be visible, hidden, iconic, or absent when the repair samples it.
    for first in [17, 18, 19, 0] {
        let mut wm = setup(true, true);
        HIDDEN.with_borrow_mut(|hidden| hidden.insert(18));
        ICONIC.set(19);
        let (entered, entry) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel();
        placement_lane::reserve(71, false, move || {
            entered.send(()).unwrap();
            held.recv_timeout(WAIT).unwrap();
        })();
        entry.recv_timeout(WAIT).unwrap();
        wm.process_event(observed(WinEvent::ObjectShow, 71, 0, 0)).unwrap();
        assert_eq!(route(&wm), (0, 0));
        script_foreground_reads(first, 71);
        release.send(()).unwrap();
        settle(71);
        assert!(HIDES.take().is_empty(), "mismatched foreground samples hid the last HWND before ingress (first={first})");
        assert!(FG_SCRIPT.with_borrow(|script| script.is_empty()), "both native reads are required (first={first})");
        assert_eq!(FG.get(), 71);
        assert!(WindowsApi::is_window_visible(71));
        assert_eq!(route(&wm), (0, 0));
        // Deliver B's actual native activation only after the destructive turn was vetoed.
        wm.consume(observed(WinEvent::SystemForeground, 71, 0, 0)).unwrap();
        assert_eq!(route(&wm), (1, 2));
    }
}

#[cfg(repair_foreground_probe)]
#[test]
fn stable_absence_releases_deferred_repair_but_unknown_visible_owner_does_not() {
    let _wm = setup(true, true);
    let key = (177, (10, 11));
    FG.set(17);
    OWNER.set((10, 0));
    assert!(!desktop_reveal::stale_repair_can_run(key, None, WindowsApi::live_repair_foreground),
        "visible foreground with an unverified owner is not evidence of absence");
    assert!(desktop_reveal::take_unprotected_repairs(WindowsApi::live_repair_foreground).is_empty());
    OWNER.set((10, 11));
    HIDDEN.with_borrow_mut(|hidden| hidden.insert(17));
    assert_eq!(desktop_reveal::take_unprotected_repairs(WindowsApi::live_repair_foreground), [key]);
    assert!(desktop_reveal::stale_repair_can_run(key, None, WindowsApi::live_repair_foreground));
    FG.set(0);
    assert!(desktop_reveal::stale_repair_can_run(key, None, WindowsApi::live_repair_foreground));
}

#[cfg(repair_foreground_probe)]
#[test]
fn unstable_collection_retains_all_debts_until_stable_unrelated_foreground() {
    let mut wm = setup(true, true);
    let owned = [172, 176];
    for hwnd in owned {
        wm.monitors[1].workspaces[2].floating.push(Window::from(hwnd));
        wm.desktop_presentation_owners.as_mut().unwrap().insert(hwnd, OWNER.get());
        FG.set(hwnd);
        assert!(!desktop_reveal::stale_repair_can_run((hwnd, OWNER.get()), None, WindowsApi::live_repair_foreground));
    }
    script_foreground_reads(17, owned[0]);
    let ready = desktop_reveal::take_unprotected_repairs(WindowsApi::live_repair_foreground);
    assert!(ready.is_empty(), "indeterminate collection dropped or released pending repairs: {ready:?}");
    assert!(FG_SCRIPT.with_borrow(|script| script.is_empty()));
    assert!(HIDES.take().is_empty());
    FG.set(17);
    wm.consume(observed(WinEvent::SystemForeground, 17, 0, 0)).unwrap();
    for hwnd in owned {
        settle(hwnd);
        assert!(!WindowsApi::is_window_visible(hwnd));
    }
    let mut writes = HIDES.take();
    writes.sort_unstable();
    assert_eq!(writes, owned.map(|hwnd| (hwnd, OWNER.get())));
}

#[test]
fn delayed_alt_tab_ingress_survives_completed_show_repair_turn() {
    for activate_before_show in [false, true] {
        let mut wm = setup(true, true);
        let (release, held) = std::sync::mpsc::channel();
        placement_lane::reserve(71, false, move || held.recv_timeout(WAIT).unwrap())();
        if activate_before_show { FG.set(71); }
        wm.process_event(observed(WinEvent::ObjectShow, 71, 0, 0)).unwrap();
        assert_eq!(route(&wm), (0, 0));
        // Independently delivered activation has not entered the hook yet.
        FG.set(71);
        release.send(()).unwrap();
        settle(71);
        assert_eq!(FG.get(), 71, "the Show repair removed genuine foreground before foreground ingress");
        assert!(WindowsApi::is_window_visible(71));
        assert_eq!(route(&wm), (0, 0));
        wm.consume(observed(WinEvent::SystemForeground, 71, 0, 0)).unwrap();
        assert_eq!(route(&wm), (1, 2));
        // Change the model again without issuing a new Show. The old visit's
        // deferred repair must not be carried into this later route.
        wm.monitors[1].focus_workspace(1).unwrap();
        FG.set(17);
        wm.consume(observed(WinEvent::SystemForeground, 17, 0, 0)).unwrap();
        assert!(HIDES.take().is_empty(), "successful activation left a repair behind");
    }
}

#[test]
fn inactive_show_is_cleaned_on_focus_loss_without_claimant_receipt() {
    for activate_before_show in [false, true] {
        let mut wm = setup(true, true);
        let (release, held) = std::sync::mpsc::channel();
        placement_lane::reserve(71, false, move || held.recv_timeout(WAIT).unwrap())();
        if activate_before_show { FG.set(71); }
        wm.process_event(observed(WinEvent::ObjectShow, 71, 0, 0)).unwrap();
        FG.set(71);
        release.send(()).unwrap();
        settle(71);
        assert_eq!(route(&wm), (0, 0));
        assert!(WindowsApi::is_window_visible(71), "an exact live claimant cannot be hidden on Show");
        assert!(HIDES.take().is_empty());
        FG.set(17);
        wm.consume(observed(WinEvent::SystemForeground, 17, 0, 0)).unwrap();
        assert_eq!(route(&wm), (0, 0));
        assert_eq!(HIDES.take(), [(71, (10, 11))]);
        assert!(!WindowsApi::is_window_visible(71));
    }
}

#[test]
fn stale_foreground_route_is_refused_then_cleaned_on_focus_loss() {
    let mut wm = setup(true, true);
    FG.set(71);
    let stale = observed(WinEvent::SystemForeground, 71, 0, 0);
    wm.monitors[1].focus_workspace(1).unwrap();
    wm.consume(stale).unwrap();
    assert_eq!(route(&wm), (0, 1));
    assert!(WindowsApi::is_window_visible(71), "stale receipt cannot authorize hiding actual foreground");
    FG.set(17);
    wm.consume(observed(WinEvent::SystemForeground, 17, 0, 0)).unwrap();
    assert_eq!(route(&wm), (0, 1));
    assert_eq!(HIDES.take(), [(71, (10, 11))]);
}

#[test]
fn deferred_repair_refuses_replaced_native_owner() {
    let mut wm = setup(true, true);
    let (release, held) = std::sync::mpsc::channel();
    placement_lane::reserve(71, false, move || held.recv_timeout(WAIT).unwrap())();
    wm.process_event(observed(WinEvent::ObjectShow, 71, 0, 0)).unwrap();
    FG.set(71);
    release.send(()).unwrap();
    settle(71);
    assert!(WindowsApi::is_window_visible(71), "repair must be deferred before replacing its owner");
    let retired = observed(WinEvent::SystemForeground, 71, 0, 0);
    FG.set(17);
    OWNER.set((20, 21));
    wm.consume(retired).unwrap();
    wm.consume(observed(WinEvent::SystemForeground, 17, 0, 0)).unwrap();
    assert_eq!(route(&wm), (0, 0));
    assert!(HIDES.take().is_empty());
    assert!(WindowsApi::is_window_visible(71));
}

#[test]
fn selected_monocle_only_presents_its_focused_member() {
    for monocle in [true, false] {
        let mut wm = setup(true, true);
        wm.monitors[1].focus_workspace(2).unwrap();
        let ws = &mut wm.monitors[1].workspaces[2];
        ws.containers[0].windows.push(Window::from(76));
        ws.floating.push(Window::from(72));
        if monocle {
            ws.monocle_container = Some(Container { windows: vec![Window::from(74), Window::from(75)], focused: 0 });
        }
        for hwnd in [72, 74, 75, 76] { wm.desktop_presentation_owners.as_mut().unwrap().insert(hwnd, OWNER.get()); }
        for hwnd in if monocle { &[71, 72, 74, 75, 76][..] } else { &[71, 72, 76][..] } {
            wm.consume(observed(WinEvent::ObjectShow, *hwnd, 0, 0)).unwrap();
            settle(*hwnd);
        }
        assert_eq!(route(&wm), (0, 2));
        assert_eq!(WindowsApi::is_window_visible(71), !monocle, "ordinary stack head leaked through selected monocle");
        assert_eq!(WindowsApi::is_window_visible(72), !monocle, "float leaked through selected monocle");
        assert!(!WindowsApi::is_window_visible(76));
        if monocle {
            assert!(WindowsApi::is_window_visible(74));
            assert!(!WindowsApi::is_window_visible(75));
        }
    }
}

#[test]
fn first_show_animated_close_progresses_with_full_event_queue() {
    for animated in [false, true] {
        let mut wm = setup(true, true);
        STARTUP.set(72);
        ANIMATION.store(animated, Ordering::Release);
        let filler = WindowManagerEvent::Manage(Window::from(17));
        for _ in 0..20 { QUEUE.0.try_send(filler).unwrap(); }
        assert!(matches!(QUEUE.0.try_send(filler), Err(std::sync::mpsc::TrySendError::Full(_))));
        let show = observed(WinEvent::ObjectShow, 72, 0, 0);
        let (done, returned) = std::sync::mpsc::channel();
        let consumer = std::thread::spawn(move || {
            wm.consume(show).unwrap();
            done.send((wm.admissions, wm.unmanages)).unwrap();
        });
        let outcome = returned.recv_timeout(WAIT);
        if outcome.is_err() { // release the predecessor's blocked self-send before joining
            assert_eq!(QUEUE.1.with_borrow(|rx| rx.try_recv().unwrap()), filler);
        }
        consumer.join().unwrap();
        let queued = QUEUE.1.with_borrow(|rx| rx.try_iter().collect::<Vec<_>>());
        assert_eq!(CLOSE_REQUESTS.take(), [72]);
        let (admissions, unmanages) = outcome.expect("animated startup close blocked on its own full event queue");
        assert!(admissions.is_empty());
        assert_eq!(unmanages, if animated { vec![72] } else { vec![] });
        assert_eq!(queued, [filler; 20]);
    }
}

#[test]
fn animated_startup_close_remanages_cancelled_app_from_distinct_producer() {
    let mut wm = setup(true, true);
    STARTUP.set(72);
    ANIMATION.store(true, Ordering::Release);
    LIVE_CLOSE.set(72);
    wm.consume(observed(WinEvent::ObjectShow, 72, 0, 0)).unwrap();
    assert_eq!(CLOSE_REQUESTS.take(), [72]);
    assert_eq!(wm.unmanages, [72]);
    assert!(wm.admissions.is_empty());
    let event = QUEUE.1.with_borrow(|rx| rx.recv_timeout(WAIT)).unwrap();
    LIVE_CLOSE.set(0);
    assert_eq!(event, WindowManagerEvent::Manage(Window::from(72)));
    wm.consume(event).unwrap();
    assert_eq!(wm.admissions, [72]);
}

#[test]
fn indistinguishable_duplicate_shows_do_not_follow_and_rehide_inactive_client() {
    let mut wm = setup(true, true);
    seed_old_receipt(71, 100);
    let a = observed(WinEvent::ObjectShow, 71, 0, 100);
    let b = observed(WinEvent::ObjectShow, 71, 0, 100);
    wm.consume(a).unwrap();
    wm.consume(b).unwrap();
    assert_eq!(route(&wm), (0, 0), "an identical ObjectShow followed the peer/old route");
    assert!(!WindowsApi::is_window_visible(71));
    assert_eq!(HIDES.take(), [(71, (10, 11))]);
    assert_eq!(NOTICES.take().len(), 2);
}

#[test]
fn late_show_obeys_live_route_not_stale_cached_or_previous_selection() {
    let mut wm = setup(true, true);
    wm.monitors[1].focus_workspace(2).unwrap();
    let delayed = observed(WinEvent::ObjectShow, 71, 0, 11);
    wm.monitors[1].focus_workspace(1).unwrap();
    wm.known_hwnds.insert(71, (1, 1)); // cache is non-authoritative
    wm.consume(delayed).unwrap();
    assert_eq!(route(&wm), (0, 1));
    assert!(!WindowsApi::is_window_visible(71));
}

#[test]
fn shown_peer_client_keeps_placement_and_never_follows() {
    let mut wm = setup(true, true);
    wm.monitors[1].focus_workspace(2).unwrap();
    wm.consume(observed(WinEvent::ObjectShow, 71, 0, 23)).unwrap();
    assert_eq!(route(&wm), (0, 2));
    assert!(WindowsApi::is_window_visible(71));
    assert!(HIDES.take().is_empty());
}

#[test]
fn native_foreground_without_any_show_reconciles_live_hidden_membership() {
    let mut wm = setup(true, true);
    wm.known_hwnds.insert(71, (1, 1));
    HIDDEN.with_borrow_mut(|hidden| hidden.insert(71));
    let obsolete_repair = desktop_reveal::stale_repair_ticket(71, OWNER.get());
    FG.set(71);
    wm.consume(observed(WinEvent::SystemForeground, 71, 0, 70)).unwrap();
    assert_eq!(route(&wm), (1, 2), "actual foreground must select the live hidden workspace without ObjectShow");
    assert!(WindowsApi::is_window_visible(71));
    assert!(!obsolete_repair.load(Ordering::Acquire));
    assert_eq!(NOTICES.take(), [WindowManagerEvent::FocusChange(WinEvent::SystemForeground, Window { hwnd: 71 })]);
}

#[test]
fn object_focus_before_real_system_foreground_cannot_steal_the_route() {
    let mut wm = setup(true, true);
    FG.set(71);
    let focus = observed(WinEvent::ObjectFocus, 71, 8, 99);
    let native = observed(WinEvent::SystemForeground, 71, 0, 99);
    wm.consume(focus).unwrap();
    assert_eq!(route(&wm), (0, 0), "object focus must not overtake the native activation");
    wm.consume(native).unwrap();
    assert_eq!(route(&wm), (1, 2));
}

#[test]
fn raw_foreground_without_live_witness_cannot_reconcile_and_retires_exposed_client() {
    let mut wm = setup(true, true);
    FG.set(71);
    let taken = observed(WinEvent::SystemForeground, 71, 0, 74);
    FG.set(17);
    wm.consume(taken).unwrap();
    assert_eq!(route(&wm), (0, 0));
    assert!(!WindowsApi::is_window_visible(71));
}

#[test]
fn queued_foreground_does_not_overrule_new_manual_navigation() {
    let mut wm = setup(true, true);
    FG.set(71);
    let queued = observed(WinEvent::SystemForeground, 71, 0, 74);
    wm.monitors[1].focus_workspace(1).unwrap();
    FG.set(17);
    wm.consume(queued).unwrap();
    assert_eq!(route(&wm), (0, 1));
    assert!(!WindowsApi::is_window_visible(71));
}

#[test]
fn cached_or_queued_higher_or_replaced_owner_cannot_lend_native_authority() {
    let mut wm = setup(true, true);
    let delayed = observed(WinEvent::ObjectShow, 71, 0, 75);
    FG.set(71);
    let pending = observed(WinEvent::SystemForeground, 71, 0, 75);
    OWNER.set((20, 21));
    wm.consume(delayed).unwrap();
    wm.consume(pending).unwrap();
    wm.consume(observed(WinEvent::ObjectShow, 71, 0, 76)).unwrap();
    assert_eq!(route(&wm), (0, 0));
    assert!(HIDES.take().is_empty());
    assert!(NOTICES.take().is_empty());
}

#[test]
fn launcher_first_show_and_corroborated_focus_keep_selected_route_despite_initial_geometry() {
    let mut wm = setup(true, true);
    let hwnd = 72; // Geometry points to monitor 1; the admitted launch route is monitor 0.
    LAUNCHER_STARTUP.set(hwnd);
    wm.consume(observed(WinEvent::ObjectShow, hwnd, 0, 1)).unwrap();
    assert_eq!(wm.admissions, [hwnd]);
    assert!(wm.monitors[0].workspaces[0].contains_window(hwnd));
    assert_eq!(wm.monitor, 0);

    // Now the HWND is managed. Duplicate Show is presentation, and a queued
    // foreground event that loses the real foreground may not select a route.
    wm.consume(observed(WinEvent::ObjectShow, hwnd, 0, 2)).unwrap();
    FG.set(hwnd);
    let stale = observed(WinEvent::SystemForeground, hwnd, 0, 3);
    FG.set(17);
    wm.consume(stale).unwrap();
    assert!(CONTINUED_FOCUS.take().is_empty());
    assert_eq!(wm.admissions, [hwnd]);

    FG.set(hwnd);
    wm.consume(observed(WinEvent::SystemForeground, hwnd, 0, 4)).unwrap();
    assert_eq!(CONTINUED_FOCUS.take(), [hwnd]);
    assert_eq!(wm.monitor, 0);
    LAUNCHER_STARTUP.set(0);
    wm.consume(observed(WinEvent::SystemForeground, hwnd, 0, 5)).unwrap();
    assert_eq!(CONTINUED_FOCUS.take(), [hwnd]);
    assert_eq!(wm.monitor, 0); // After association, actual managed membership still wins.
}

#[test]
fn first_app_show_and_manage_keep_admission_without_duplicate_tiles() {
    let mut wm = setup(true, true);
    let raw = observed(WinEvent::ObjectShow, 72, 0, 101);
    wm.consume(raw).unwrap();
    wm.consume(raw).unwrap();
    wm.consume(WindowManagerEvent::Manage(Window { hwnd: 74 })).unwrap();
    assert_eq!(wm.admissions, [72, 74]);
    assert!(wm.monitors[1].workspaces[0].contains_window(72));
}

#[test]
fn legacy_modes_and_minimize_or_uncloak_keep_the_old_reconciliation() {
    for (armed, used, event) in [(false, true, WinEvent::ObjectShow), (true, false, WinEvent::ObjectShow),
                                 (true, true, WinEvent::SystemMinimizeEnd), (true, true, WinEvent::ObjectUncloaked)] {
        let mut wm = setup(armed, used);
        wm.consume(observed(event, 71, 0, 101)).unwrap();
        assert_eq!(route(&wm), (1, 2));
        assert!(HIDES.take().is_empty());
    }
    let mut wm = setup(true, true);
    SPECIAL.set(71);
    // The existing app-rule/special eligibility runs later, outside the probe.
    wm.consume(observed(WinEvent::ObjectShow, 71, 0, 103)).unwrap();
    assert!(HIDES.take().is_empty());
    assert_eq!(route(&wm), (1, 2));
    for (hwnd, child) in [(71, 1), (73, 0)] {
        assert!(matches!(observed(WinEvent::ObjectShow, hwnd, child, 104), WindowManagerEvent::Show(..)));
    }
}

#[derive(Clone, Copy, PartialEq)]
struct WPARAM(usize);
#[derive(Clone, Copy, PartialEq)]
struct LPARAM(isize);
#[derive(Clone, Copy, PartialEq)]
struct LRESULT(isize);
struct Flag(u32);
const LLKHF_UP: Flag = Flag(0x80);
const LLKHF_INJECTED: Flag = Flag(0x10);
const MARKER: usize = 487;
const SHIFT: u8 = 1;
const CTRL: u8 = 2;
const ALT: u8 = 4;
const SUPER: u8 = 8;
const HC_ACTION: u32 = 0;
struct KBDLLHOOKSTRUCT { flags: Flag, vkCode: u32, dwExtraInfo: usize, time: u32 }
static MODS: AtomicU8 = AtomicU8::new(0);
static OTHER_KEY: AtomicBool = AtomicBool::new(false);
struct Mutex<T>(std::sync::Mutex<T>);
impl<T> Mutex<T> {
    const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
    fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
    fn read(&self) -> MutexGuard<'_, T> { self.lock() }
}
static TABLE: LazyLock<Mutex<Vec<Compiled>>> = LazyLock::new(|| Mutex::new(Vec::new()));
#[derive(PartialEq, Copy, Clone)]
enum Trigger { Key(u32) }
#[derive(Clone)]
struct Flags { non_consuming: bool, release: bool, repeat: bool }
#[derive(Clone)]
struct Bind { dispatcher: String, flags: Flags }
struct Compiled { trigger: Trigger, bind: Bind, mods: u8 }
unsafe fn CallNextHookEx(_: Option<()>, _: i32, _: WPARAM, _: LPARAM) -> LRESULT {
    DELIVERED.set(DELIVERED.get() + 1);
    LRESULT(0)
}
fn matching(_: Trigger, _: u8, released: bool) -> Vec<Bind> {
    if released { Vec::new() } else { MATCHED.with_borrow(Clone::clone) }
}
fn queue(_: &Bind) {}
fn inject_mask() {}
mod game_mode { pub fn active() -> bool { false } }
use hook::key;
mod hook {
    use super::*;
    use std::sync::atomic::AtomicU32;
    thread_local! { static DOWN: RefCell<HashSet<u32>> = RefCell::new(HashSet::new()); }
    #[allow(non_snake_case)]
    mod windows { pub mod Win32 { pub mod UI { pub mod Input { pub mod KeyboardAndMouse {
        pub unsafe fn GetAsyncKeyState(vk: i32) -> i16 {
            if crate::hook::DOWN.with_borrow(|keys| keys.contains(&(vk as u32))) { i16::MIN } else { 0 }
        }
    }}}}}
    /* KEYBOARD */
    pub(super) fn key(vk: u32, flags: u32) {
        let data = KBDLLHOOKSTRUCT { flags: Flag(flags), vkCode: vk, dwExtraInfo: 0, time: 100 };
        unsafe { keyboard_proc(0, WPARAM(0), LPARAM(&data as *const _ as isize)); }
        // GetAsyncKeyState sees the previous state until this hook returns.
        DOWN.with_borrow_mut(|keys| {
            if flags & LLKHF_UP.0 != 0 { keys.remove(&vk); } else { keys.insert(vk); }
        });
    }
}

#[test]
fn purposeful_real_keys_reaching_visible_fallback_invalidate_but_control_events_do_not() {
    let initial = desktop_reveal::input_revision();
    FG.set(17); // visible unmanaged app
    key(0x41, 0);
    key(0x41, 0x90); // synthetic release does not rearm physical repeat
    key(0x41, 0); // repeat
    key(0x41, 0x80);
    key(0x42, 0x10); // injected, not our own marker
    key(0x42, 0x90);
    key(0x5b, 0);
    key(0x44, 0); // Win+D
    key(0x44, 0x80);
    key(0x5b, 0x80);
    assert_eq!(desktop_reveal::input_revision() - initial, 1);
    let delivered = DELIVERED.get();
    MATCHED.with_borrow_mut(|m| m.push(Bind { dispatcher: "workspace".into(), flags: Flags { non_consuming: false, release: false, repeat: false } }));
    key(0x43, 0);
    assert_eq!(DELIVERED.get(), delivered);
    assert_eq!(desktop_reveal::input_revision() - initial, 1);
    MATCHED.with_borrow_mut(|m| { m[0].dispatcher = "toggledesktop".into(); m[0].flags.non_consuming = true; });
    key(0x45, 0);
    assert_eq!(DELIVERED.get(), delivered + 1);
    assert_eq!(desktop_reveal::input_revision() - initial, 1);
    MATCHED.with_borrow_mut(Vec::clear);
    FG.set(0);
    key(0x46, 0);
    assert_eq!(desktop_reveal::input_revision() - initial, 1);
    FG.set(17);
    key(0x47, 0x10); // synthetic down does not hide the next physical down
    key(0x47, 0);
    assert_eq!(desktop_reveal::input_revision() - initial, 2);
}
#[test]
fn separate_maximized_member_restored_beside_monocle_is_not_rehidden() {
    let mut wm = setup(true, true);
    wm.monitors[1].focus_workspace(2).unwrap();
    let ws = &mut wm.monitors[1].workspaces[2];
    ws.monocle_container = Some(Container { windows: vec![Window::from(74)], focused: 0 });
    ws.maximized_window = Some(Window::from(75));
    ws.floating.push(Window::from(76));
    for hwnd in [74, 75, 76] { wm.desktop_presentation_owners.as_mut().unwrap().insert(hwnd, OWNER.get()); }
    for hwnd in [71, 74, 75, 76] {
        wm.consume(observed(WinEvent::ObjectShow, hwnd, 0, 0)).unwrap();
        settle(hwnd);
    }
    assert!(WindowsApi::is_window_visible(75), "passive Show re-hid restored separate maximized member");
    assert!(WindowsApi::is_window_visible(74));
    assert!(!WindowsApi::is_window_visible(71) && !WindowsApi::is_window_visible(76));
    assert_eq!(route(&wm), (0, 2));
}
#[test]
fn explicit_unmanage_hands_off_inverse_only_after_last_membership_and_matching_owner() {
    for (explicit, replaced, peer_member) in [(true, false, false), (false, false, false), (true, true, false), (true, false, true)] {
        let mut wm = setup(true, true);
        wm.focus_monitor(1).unwrap();
        wm.monitors[1].focus_workspace(2).unwrap();
        let window = Window::from(71);
        let owner = OWNER.get();
        DETACH_CUSTODY.with_borrow_mut(|m| m.insert(71, owner));
        if peer_member { wm.monitors[0].workspaces[0].floating.push(window); }
        let event = if explicit { WindowManagerEvent::UnmanageExplicit(window, owner) }
            else { WindowManagerEvent::Unmanage(window) }; // the animated close producer
        if replaced { OWNER.set((20, 21)); }
        wm.consume(event).unwrap();
        let expected = if explicit && !replaced && !peer_member { vec![71] } else { vec![] };
        assert_eq!(DETACH_RELEASES.take(), expected, "explicit Unmanage did not hand off its desktop inverse");
        assert_eq!(wm.focused_workspace().unwrap().contains_window(71), replaced,
                   "explicit={explicit} replaced={replaced} peer_member={peer_member}");
        assert_eq!(wm.monitors[0].workspaces[0].contains_window(71), peer_member);
    }
}

#[test]
fn explicit_unmanage_finds_the_only_membership_on_an_unfocused_monitor() {
    let mut wm = setup(true, true);
    wm.monitors[1].focus_workspace(2).unwrap();
    let owner = OWNER.get();
    DETACH_CUSTODY.with_borrow_mut(|m| m.insert(71, owner));
    assert!(wm.monitors[1].workspaces[2].contains_window(71));
    wm.consume(WindowManagerEvent::UnmanageExplicit(Window::from(71), owner)).unwrap();
    assert!(!wm.monitors[1].workspaces[2].contains_window(71));
    assert_eq!(wm.focused_monitor_idx(), 0);
    assert_eq!(DETACH_RELEASES.take(), vec![71]);
}
