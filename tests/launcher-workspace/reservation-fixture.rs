// Reservation and release consumer; only OS/environment collaborators are held or recorded.
#![allow(dead_code, non_snake_case, unused_imports, unused_macros, unused_variables)]
extern crate self as eyre;
extern crate self as tracing;
type Result<T> = std::result::Result<T, &'static str>;
macro_rules! info { ($($x:tt)*) => {}; }
macro_rules! warning_stub { ($($x:tt)*) => {}; }
macro_rules! bail { ($s:literal) => {return Err($s)}; }
pub(crate) use {info, warning_stub as warn};
use std::{cell::{Cell, RefCell, RefMut}, collections::{HashMap, VecDeque}, sync::Mutex, time::Instant};

#[path = IDENTITY_PATH]
mod identities;
#[path = POLICY_PATH]
mod policy;
use identities::WorkspaceRouteIdentity;
use policy::{Lease, Location, NativeForeground};
thread_local! {
    static EPOCH: Cell<u64> = const { Cell::new(1) };
    static REVEAL_INPUT: Cell<u64> = const { Cell::new(0) };
    static FOREGROUND_ROUTE: Cell<u64> = const { Cell::new(0) };
    static FOREGROUND: Cell<isize> = const { Cell::new(11) };
    static FOCUS_EFFECTS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    static VISIBILITY: RefCell<Vec<(isize, bool)>> = const { RefCell::new(Vec::new()) };
    static CANVAS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
    static PALETTE: Cell<Fault> = const { Cell::new(Fault::None) };
    static NATIVE_RESUME: Cell<usize> = const { Cell::new(0) };
    static PALETTE_ERRORS: Cell<usize> = const { Cell::new(0) };
    static CONFIGURED: Cell<Option<i64>> = const { Cell::new(None) };
    static REPLACEMENT: Cell<bool> = const { Cell::new(false) };
    static DESTROYED: Cell<bool> = const { Cell::new(false) };
}
#[derive(Copy, Clone, PartialEq, Eq)]
enum Fault { None, Palette, ChangedForeground, Canvas, ConfigureTail, ReplaceOriginHwnd, DestroyOriginHwnd }
#[cfg(not(retirement_probe))]
mod quit { pub fn requested() -> bool { false } }
#[cfg(retirement_probe)]
mod quit {
    use std::sync::{Condvar, Mutex, atomic::{AtomicBool, Ordering}};
    use std::time::Duration;
    QUIT_INGRESS
}
RETIREMENT_FIXTURE
mod desktop_reveal {
    pub fn note_app_input() { crate::REVEAL_INPUT.update(|revision| revision + 1); }
    pub fn route_changed() { crate::FOREGROUND_ROUTE.update(|revision| revision + 1); }
}
mod rules {
    pub fn has_workspace_rule(id: i64) -> bool { crate::CONFIGURED.get() == Some(id) }
}
mod special {
    pub fn canvas_snapshot() -> (Vec<isize>, Option<(usize, usize)>) { (vec![28], crate::CANVAS.get()) }
    pub fn with_canvas_selection<T>(f: impl FnOnce(Option<(usize, usize)>) -> T) -> T { f(crate::CANVAS.get()) }
}
mod hypr {
    pub mod game_mode { pub fn follow_workspace(_: &mut crate::WindowManager, _: (usize, usize)) {} }
    // This predates numbered mode; the launcher custody traces are off-mode controls.
    pub fn numbered_workspaces() -> bool { false }
    pub fn check_numbered_workspace_slot(_: usize) -> crate::Result<()> { Ok(()) }
    pub mod launch_workspace {
    #[cfg(retirement_probe)] pub(crate) use crate::{Retirement, prod::apply_retirement, retirement::wake_retirements};
    pub fn navigation_changed() { crate::EPOCH.update(|e| e + 1); }
} }
mod animation {
    pub fn suppress_movement_animations_after_workspace_switch() {}
    pub mod workspace {
        pub fn workspace_shown(_: isize, _: (), _: &std::collections::VecDeque<crate::Workspace>, _: usize) {}
        pub fn workspace_shown_immediately(_: isize, _: usize) {}
    }
}
const IDS_PER_MONITOR: usize = 10;
fn workspace_id(index: usize, slot: usize) -> i64 { (index*10 + slot + 1) as i64 }
static LAST_WORKSPACE_FOCUS: Clock = Clock;
struct Clock;
impl Clock { fn lock(&self) -> Box<Option<Instant>> { Box::new(None) } }
struct State;
impl From<&WindowManager> for State { fn from(_: &WindowManager) -> State { State } }
struct Notification { event: NotificationEvent, state: State }
enum NotificationEvent { Socket(SocketMessage) }
enum SocketMessage { FocusWorkspaceNumber(usize) }
fn notify_subscribers(_: Notification, _: bool) -> Result<()> { Ok(()) }
trait OptionExt<T> { fn ok_or_eyre(self, msg: &'static str) -> Result<T>; }
impl<T> OptionExt<T> for Option<T> { fn ok_or_eyre(self, msg: &'static str) -> Result<T> { self.ok_or(msg) } }

#[derive(Clone, Copy)]
struct Window { hwnd: isize }
impl Window {
    fn focus(self, _: bool) -> Result<()> { FOCUS_EFFECTS.with_borrow_mut(|c| c.push(self.hwnd)); Ok(()) }
    fn restore(self) { VISIBILITY.with_borrow_mut(|c| c.push((self.hwnd, true))); }
    fn visible_workspace_owner(self) -> Option<(u32, u32)> {
        (self.hwnd != 24 && unsafe { IsWindow(Some(HWND(self.hwnd as _))).as_bool() })
            .then(|| WindowsApi::window_thread_process_id(self.hwnd))
    }
    fn restore_for_workspace_owner(self, owner: (u32, u32)) {
        if unsafe { IsWindow(Some(HWND(self.hwnd as _))).as_bool() }
            && owner == WindowsApi::window_thread_process_id(self.hwnd)
        {
            self.restore();
        }
    }
}
#[derive(Default)]
struct Container(Vec<Window>);
impl Container {
    fn focused_window(&self) -> Option<&Window> { self.0.first() }
    fn focused_window_mut(&mut self) -> Option<&mut Window> { self.0.first_mut() }
    fn windows(&self) -> &[Window] { &self.0 }
    fn restore(&self) { self.0[0].restore(); }
    fn focus_window(&mut self, _: usize) {}
    fn focused_window_idx(&self) -> usize { 0 }
}
#[derive(Default)]
enum WorkspaceLayer { #[default] Tiling }
#[derive(Default)]
struct Workspace {
    launch_identity: WorkspaceRouteIdentity, name: Option<String>, workspace_config: Option<()>,
    scoped_layout: Option<&'static str>,
    tiles: Vec<Container>, monocle_container: Option<Container>, maximized_window: Option<Window>,
    floats: Vec<Window>, layer: WorkspaceLayer,
}
type Wallpaper = ();
impl Workspace {
    fn containers(&self) -> &[Container] { &self.tiles }
    fn containers_mut(&mut self) -> &mut [Container] { &mut self.tiles }
    fn floating_windows(&self) -> &[Window] { &self.floats }
    fn focused_container_idx(&self) -> usize { 0 }
    fn focused_container_mut(&mut self) -> Option<&mut Container> { self.tiles.first_mut() }
    fn focused_floating_window(&self) -> Option<&Window> { self.floats.first() }
    fn member_windows(&self) -> impl Iterator<Item = Window> + '_ {
        self.floats.iter().chain(self.tiles.iter().flat_map(|container| container.windows())).copied()
    }
    fn is_empty(&self) -> bool { self.tiles.is_empty() && self.monocle_container.is_none() && self.maximized_window.is_none() && self.floats.is_empty() }
    fn hide(&mut self, _: Option<isize>) {
        for window in self.tiles.iter().flat_map(|c| c.windows()) { VISIBILITY.with_borrow_mut(|c| c.push((window.hwnd, false))); }
    }
    fn apply_wallpaper(&self, _: isize, _: &Option<Wallpaper>) -> Result<()> {
        let fault = if self.name.is_none() { PALETTE.replace(Fault::None) } else { Fault::None };
        if fault == Fault::None { return Ok(()); }
        PALETTE_ERRORS.update(|n| n + 1);
        if fault == Fault::ChangedForeground { FOREGROUND.set(92); }
        if fault == Fault::Canvas { CANVAS.set(Some((1, 1))); }
        if fault == Fault::ConfigureTail { CONFIGURED.set(Some(workspace_id(1, 1))); }
        if fault == Fault::ReplaceOriginHwnd { REPLACEMENT.set(true); }
        if fault == Fault::DestroyOriginHwnd { DESTROYED.set(true); }
        Err("injected native palette failure")
    }
    WORKSPACE_RESTORE
}
struct Ring<T>(VecDeque<T>, usize);
impl<T> Ring<T> {
    fn focus(&mut self, idx: usize) { self.1 = idx; }
    fn focused_idx(&self) -> usize { self.1 }
}
#[derive(Default)]
struct Reveal;
impl Reveal { fn clear(&mut self) {} }
struct Monitor {
    id: isize, workspaces: Ring<Workspace>, desktop_reveal: Reveal, wallpaper: Option<Wallpaper>, work_area_size: (),
    last_focused_workspace: Option<usize>, workspace_names: HashMap<usize, String>,
    scoped_layout: Option<&'static str>,
}
impl Monitor {
    // The numbered-workspace host executes the actual layout constructor.
    // Here its marker witnesses which monitor provided the fresh room.
    fn fresh_workspace(&self) -> Workspace { Workspace { scoped_layout: self.scoped_layout, ..Default::default() } }
    fn focused_workspace_idx(&self) -> usize { self.workspaces.focused_idx() }
    fn focused_workspace(&self) -> Option<&Workspace> { self.workspaces().get(self.focused_workspace_idx()) }
    fn focused_workspace_mut(&mut self) -> Option<&mut Workspace> { let idx = self.focused_workspace_idx(); self.workspaces_mut().get_mut(idx) }
    fn workspaces(&self) -> &VecDeque<Workspace> { &self.workspaces.0 }
    fn workspaces_mut(&mut self) -> &mut VecDeque<Workspace> { &mut self.workspaces.0 }
    fn ensure_workspace_count(&mut self, n: usize) { if self.workspaces().len() < n { self.workspaces_mut().resize_with(n, Workspace::default); } }
    MONITOR_LOAD
    MONITOR_FOCUS
}
#[derive(Default)]
struct NativeOnly {
    #[cfg(retirement_probe)]
    after_drain: Option<std::sync::mpsc::Sender<()>>,
}
#[cfg(retirement_probe)]
impl NativeOnly {
    fn next<T>(&mut self, receiver: &crossbeam_channel::Receiver<T>) -> std::result::Result<T, crossbeam_channel::TryRecvError> {
        let event = receiver.try_recv();
        if matches!(event, Err(crossbeam_channel::TryRecvError::Empty)) && let Some(done) = self.after_drain.take() {
            done.send(()).unwrap();
        }
        event
    }
}
struct WindowManager { follow_ups: NativeOnly, monitors: Ring<Monitor>, is_paused: bool, mouse_follows_focus: bool, known_hwnds: HashMap<isize,(usize,usize)> }
impl WindowManager {
    fn tidy_dynamic_workspaces(&mut self) { unreachable!("numbered workspaces disabled in this fixture") }
    fn focused_monitor_idx(&self) -> usize { self.monitors.focused_idx() }
    fn focused_monitor(&self) -> Option<&Monitor> { self.monitors().get(self.focused_monitor_idx()) }
    fn focused_monitor_mut(&mut self) -> Option<&mut Monitor> { let idx = self.focused_monitor_idx(); self.monitors_mut().get_mut(idx) }
    fn focused_workspace_idx_for_monitor_idx(&self, index: usize) -> Result<usize> { Ok(self.monitors()[index].focused_workspace_idx()) }
    fn monitors(&self) -> &VecDeque<Monitor> { &self.monitors.0 }
    fn monitors_mut(&mut self) -> &mut VecDeque<Monitor> { &mut self.monitors.0 }
    fn clear_desktop_reveal(&mut self) {}
    fn update_focused_workspace(&mut self, _: bool, _: bool) -> Result<()> { Ok(()) }
    MANAGER_MONITOR
    MANAGER_WORKSPACE
}

#[derive(Clone, Copy, PartialEq, Eq)] struct HWND(*mut core::ffi::c_void);
#[derive(Clone, Copy)] struct HMONITOR(*mut core::ffi::c_void);
struct Bool(bool);
impl Bool { fn as_bool(self) -> bool { self.0 } }
#[derive(Default)] struct POINT;
const MONITOR_DEFAULTTONULL: u32 = 0;
unsafe fn GetForegroundWindow() -> HWND { HWND(FOREGROUND.get() as _) }
unsafe fn GetShellWindow() -> HWND { HWND(29 as _) }
unsafe fn IsWindow(hwnd: Option<HWND>) -> Bool {
    Bool(hwnd.is_some_and(|h| !h.0.is_null() && !(h.0 as isize == 21 && DESTROYED.get())))
}
unsafe fn MonitorFromWindow(hwnd: HWND, _: u32) -> HMONITOR { HMONITOR((hwnd.0 as isize / 10) as _) }
unsafe fn MonitorFromPoint(_: POINT, _: u32) -> HMONITOR { HMONITOR(2usize as _) }
unsafe fn GetCursorPos(_: &mut POINT) -> Result<()> { Ok(()) }
fn pid_of(hwnd: HWND) -> u32 { hwnd.0 as u32 + 100 }
struct WindowsApi;
impl WindowsApi {
    fn window_thread_process_id(hwnd: isize) -> (u32, u32) {
        let different_owner = if hwnd == 21 && REPLACEMENT.get() { 1000 } else { 0 };
        (pid_of(HWND(hwnd as _)) + different_owner, hwnd as u32 + 200 + different_owner)
    }
}
fn native_device(id: isize) -> Option<String> { (id > 0).then(|| id.to_string()) }
fn monitor_index(wm: &WindowManager, id: isize, device: &str) -> Option<usize> {
    let mut found = wm.monitors().iter().enumerate().filter(|(_, m)| m.id == id && m.id.to_string() == device);
    let (index, _) = found.next()?;
    found.next().is_none().then_some(index)
}
fn observe_wm(_: &WindowManager) -> u64 { EPOCH.get() }
fn on_associated_desktop(_: &WindowManager) -> bool { true }
struct Running { lease: Lease }
struct Active(Mutex<Vec<Running>>);
impl Active { fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Running>> { self.0.lock().unwrap() } }
static ACTIVE: Active = Active(Mutex::new(Vec::new()));
struct Retirement { lease: Lease, device: String, owned: Option<(u32, std::sync::Arc<ProcessCustody>)> }
struct ProcessCustody(std::sync::mpsc::Sender<()>);
impl Drop for ProcessCustody { fn drop(&mut self) { let _ = self.0.send(()); } }
const WAIT_TIMEOUT: u32 = 258;
unsafe fn WaitForSingleObject(_: u32, _: u32) -> u32 { WAIT_TIMEOUT }
fn raw(_: &u32) -> u32 { 1 }
fn receive_line(_: u32, _: Instant) -> Option<String> { Some("release\n".into()) }
struct Custody { peer: u32, job: u32 }
struct Shared(RefCell<WindowManager>);
impl Shared { fn try_lock_until(&self, _: Instant) -> Option<RefMut<'_, WindowManager>> { self.0.try_borrow_mut().ok() } }
struct PreparedChild<'a>(&'a Shared);
impl PreparedChild<'_> {
    fn release(self, _: &u32) -> bool {
        assert!(self.0.0.try_borrow_mut().is_err(), "irreversible release must run under WM lock");
        NATIVE_RESUME.update(|n| n+1);
        true
    }
}
mod prod {
    use super::*;
    LOCATION_CODE
    RESERVATION_CODE
    pub(super) fn try_reserve(wm: &mut WindowManager, index: usize) -> Option<Lease> {
        reserve(wm, index, (index+1) as isize, &(index+1).to_string())
    }
    pub(super) fn decide_release(shared: &Shared, lease: Lease) -> bool {
        let child = PreparedChild(shared);
        let custody = Custody { peer: 1, job: 2 };
        let (pipe, device) = (1, lease.temporary.monitor.to_string());
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        RELEASE_CODE
        released
    }
    pub(super) fn clean(wm: &mut WindowManager, lease: Lease) { cleanup(wm, lease, "2"); }
}

mod schedule {
    use super::*;
    pub(super) fn setup() -> WindowManager {
        EPOCH.set(1); REVEAL_INPUT.set(0); FOREGROUND_ROUTE.set(0); FOREGROUND.set(11); CANVAS.set(None); PALETTE.set(Fault::None); CONFIGURED.set(None);
        FOCUS_EFFECTS.with_borrow_mut(|v| v.clear()); VISIBILITY.with_borrow_mut(|v| v.clear());
        PALETTE_ERRORS.set(0); NATIVE_RESUME.set(0);
        REPLACEMENT.set(false); DESTROYED.set(false);
        fn monitor(id: isize) -> Monitor {
            let mut origin = Workspace { name: Some("origin".into()), tiles: vec![Container(vec![Window { hwnd: id*10+1 }])], ..Default::default() };
            origin.launch_identity.capture().unwrap();
            Monitor { id, workspaces: Ring([origin].into(), 0), desktop_reveal: Reveal, wallpaper: None, scoped_layout: None,
                      work_area_size: (), last_focused_workspace: None, workspace_names: HashMap::new() }
        }
        WindowManager { follow_ups: NativeOnly::default(), monitors: Ring([monitor(1), monitor(2)].into(), 0), is_paused: false, mouse_follows_focus: false, known_hwnds: HashMap::new() }
    }
    #[test] fn clean_release_keeps_exact_prepared_route() {
        let mut wm = setup();
        let lease = prod::try_reserve(&mut wm, 1).unwrap();
        assert_eq!((wm.focused_monitor_idx(), wm.monitors()[1].focused_workspace_idx(), wm.monitors()[1].workspaces().len()), (1, 1, 2));
        assert!(prod::decide_release(&Shared(RefCell::new(wm)), lease));
        assert_eq!(NATIVE_RESUME.get(), 1);
    }
    #[test] fn launcher_navigation_retires_queued_reveal_input_even_on_same_monitor() {
        for index in [0, 1] {
            let mut wm = setup();
            let queued_revision = REVEAL_INPUT.get();
            let foreground_route = FOREGROUND_ROUTE.get();
            assert!(prod::try_reserve(&mut wm, index).is_some());
            assert_eq!(REVEAL_INPUT.get(), queued_revision + 1, "an older deferred reveal press must have a stale revision");
            assert_eq!(FOREGROUND_ROUTE.get(), foreground_route + 1, "the old native activation route must also retire");
        }
    }
    #[test] fn ordinary_workspace_load_keeps_activation() {
        let mut wm = setup();
        assert!(wm.focus_workspace(0).is_ok());
        assert_eq!(VISIBILITY.with_borrow(|v| v.clone()), [(11, true)]);
        assert_eq!(FOCUS_EFFECTS.with_borrow(|v| v.clone()), [11]);
    }
    #[test] fn late_foreign_window_without_navigation_never_reaches_release() {
        let mut wm = setup();
        let lease = prod::try_reserve(&mut wm, 1).unwrap();
        wm.monitors_mut()[1].workspaces_mut()[1].floats.push(Window { hwnd: 27 });
        assert_eq!(EPOCH.get(), lease.navigation);
        let shared = Shared(RefCell::new(wm));
        assert!(!prod::decide_release(&shared, lease), "foreign app admitted after commit reached irreversible release");
        assert_eq!(NATIVE_RESUME.get(), 0);
        assert_eq!(shared.0.borrow().monitors()[1].workspaces()[1].floats[0].hwnd, 27);
    }
    #[test] fn late_canvas_without_navigation_never_reaches_release() {
        let mut wm = setup();
        let lease = prod::try_reserve(&mut wm, 1).unwrap();
        CANVAS.set(Some((1, 1)));
        assert_eq!(EPOCH.get(), lease.navigation);
        assert!(!prod::decide_release(&Shared(RefCell::new(wm)), lease), "late canvas reached irreversible release");
        assert_eq!(NATIVE_RESUME.get(), 0);
    }
    #[test] fn palette_error_restores_exact_original_and_previous_monitor_without_focus_steal() {
        let mut wm = setup();
        let origin = wm.monitors()[1].workspaces()[0].launch_identity.get();
        PALETTE.set(Fault::Palette);
        assert!(prod::try_reserve(&mut wm, 1).is_none());
        assert_eq!(PALETTE_ERRORS.get(), 1, "real load reached the injected wallpaper failure");
        assert_eq!((wm.focused_monitor_idx(), wm.monitors()[1].focused_workspace_idx(), wm.monitors()[1].workspaces().len()), (0, 0, 1), "failed reservation remained selected or unreclaimed");
        assert_eq!(wm.monitors()[1].workspaces()[0].launch_identity.get(), origin);
        assert_eq!(wm.monitors()[1].last_focused_workspace, None);
        assert_eq!(wm.monitors()[0].workspaces().len(), 1);
        assert_eq!(FOREGROUND.get(), 11);
        assert!(FOCUS_EFFECTS.with_borrow(|v| v.is_empty()));
        assert_eq!(VISIBILITY.with_borrow(|v| v.clone()), [(21, false), (21, true)]);
    }
    #[test] fn palette_error_does_not_override_changed_native_foreground_or_canvas() {
        for fault in [Fault::ChangedForeground, Fault::Canvas] {
            let mut wm = setup();
            PALETTE.set(fault);
            assert!(prod::try_reserve(&mut wm, 1).is_none());
            assert_eq!((wm.focused_monitor_idx(), wm.monitors()[1].focused_workspace_idx(), wm.monitors()[1].workspaces().len()), (1, 1, 2));
            assert_eq!(PALETTE_ERRORS.get(), 1);
            assert!(FOCUS_EFFECTS.with_borrow(|v| v.is_empty()));
            assert_eq!(VISIBILITY.with_borrow(|v| v.clone()), [(21, false)]);
        }
    }
    #[test] fn failed_or_late_cleanup_does_not_delete_replaced_or_foreign_tail() {
        for foreign in [false, true] {
            let mut wm = setup();
            let lease = prod::try_reserve(&mut wm, 1).unwrap();
            wm.monitors_mut()[1].focus_existing_workspace(0);
            if foreign { wm.monitors_mut()[1].workspaces_mut()[1].floats.push(Window { hwnd: 27 }); }
            else { wm.monitors_mut()[1].workspaces_mut()[1] = Workspace::default(); }
            prod::clean(&mut wm, lease);
            assert_eq!(wm.monitors()[1].workspaces().len(), 2);
        }
    }
    #[test] fn failed_reservation_restores_prior_selection_but_keeps_newly_configured_tail() {
        let mut wm = setup();
        PALETTE.set(Fault::ConfigureTail);
        assert!(prod::try_reserve(&mut wm, 1).is_none());
        assert_eq!(PALETTE_ERRORS.get(), 1);
        assert_eq!((wm.focused_monitor_idx(), wm.monitors()[1].focused_workspace_idx()), (0, 0), "must still invert the selection when the tail becomes configured");
        assert_eq!(wm.monitors()[1].workspaces().len(), 2, "must not collect newly configured tail");
    }
    #[test] fn palette_error_restores_selection_without_showing_replacement_hwnd() {
        let mut wm = setup();
        PALETTE.set(Fault::ReplaceOriginHwnd);
        assert!(prod::try_reserve(&mut wm, 1).is_none());
        assert_eq!(PALETTE_ERRORS.get(), 1);
        assert!(REPLACEMENT.get());
        assert_eq!((wm.focused_monitor_idx(), wm.monitors()[1].focused_workspace_idx(), wm.monitors()[1].workspaces().len()), (0, 0, 1));
        assert_eq!(VISIBILITY.with_borrow(|v| v.clone()), [(21, false)]);
        assert!(FOCUS_EFFECTS.with_borrow(|v| v.is_empty()));
    }
    #[test] fn failed_load_restores_survivor_but_not_replaced_or_inactive_members() {
        verify_surviving_head(Fault::ReplaceOriginHwnd);
    }
    #[test] fn failed_load_restores_survivor_but_not_destroyed_or_inactive_members() {
        verify_surviving_head(Fault::DestroyOriginHwnd);
    }
    fn verify_surviving_head(fault: Fault) {
        let mut wm = setup();
        let origin = &mut wm.monitors_mut()[1].workspaces_mut()[0];
        // 21 will be lost. 22 is a non-selected stack member even if sampled
        // physically visible; 24 is a selected head not previously visible.
        origin.tiles[0].0.push(Window { hwnd: 22 });
        origin.tiles.push(Container(vec![Window { hwnd: 23 }]));
        origin.tiles.push(Container(vec![Window { hwnd: 24 }]));
        PALETTE.set(fault);
        assert!(prod::try_reserve(&mut wm, 1).is_none());
        assert_eq!(PALETTE_ERRORS.get(), 1);
        assert_eq!((wm.focused_monitor_idx(), wm.monitors()[1].focused_workspace_idx(), wm.monitors()[1].workspaces().len()), (0, 0, 1));
        let after = VISIBILITY.with_borrow(|v| v.clone());
        assert!(after.contains(&(21, false)) && after.contains(&(23, false)), "both visible candidates reached the real load hide");
        assert_eq!(after.iter().filter(|(_, shown)| *shown).copied().collect::<Vec<_>>(), [(23, true)], "only the surviving visible stack head may be restored");
        assert_eq!(FOREGROUND.get(), 11);
        assert!(FOCUS_EFFECTS.with_borrow(|v| v.is_empty()));
    }
}
