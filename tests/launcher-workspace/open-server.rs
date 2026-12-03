// Link the complete shipping open receiver. Only model, native and transport
// effects are supplied by the fixture. Each scenario owns a fresh process.
#![allow(dead_code, non_snake_case, unused_imports)]
use std::{
    collections::HashMap,
    io::Write,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicIsize, AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
#[path = "IDENTITY"]
mod identity;
#[path = "POLICY"]
mod policy;
use identity::WorkspaceRouteIdentity;
use policy::{Location, StartupWitness};
type ExistingWorkspacePlacement = ((usize, usize), (u32, u32));
// TOP_LEVEL_RECEIPT
mod desktop_reveal {
    // FOREGROUND_LEDGER
}
mod transparency_manager { pub fn send_notification() {} }
mod stackbar_manager { pub fn send_notification() {} }
#[derive(Clone, Copy, PartialEq)]
enum WinEvent { ObjectShow, ObjectNameChange, ObjectFocus, SystemForeground }

#[derive(Clone, Copy)]
enum WindowManagerEvent {
    Show(WinEvent, Window),
    FocusChange(WinEvent, Window),
    Uncloak(u32, Window),
    Manage(Window),
    MoveResizeEnd(u32, Window),
    TopLevelObservation(WinEvent, Window, (u32,u32), u64),
}
mod hypr {
    pub mod launch_workspace {
        use crate::WindowManager;
        pub(crate) type ExistingWorkspacePlacement = crate::ExistingWorkspacePlacement;
        pub(crate) fn exact_window_monitor(hwnd: isize) -> isize {
            if hwnd == 40 { crate::CHILD_PHYSICAL.load(crate::SeqCst) } else { crate::exact_window_monitor(hwnd) }
        }
        pub(crate) fn existing_workspace_placement(wm: &WindowManager, hwnd: isize) -> Option<ExistingWorkspacePlacement> {
            crate::host::placement(wm, hwnd)
        }
    }
}
fn case() -> String {
    std::env::args().nth(1).unwrap()
}
static EPOCH: AtomicU64 = AtomicU64::new(1);
static FG: AtomicIsize = AtomicIsize::new(21);
static STARTS: AtomicU64 = AtomicU64::new(0);
static VISITS: AtomicU64 = AtomicU64::new(0);
struct Mutex<T>(std::sync::Mutex<T>);
impl<T> Mutex<T> {
    const fn new(t: T) -> Self {
        Self(std::sync::Mutex::new(t))
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, T> {
        self.0.lock().unwrap()
    }
    fn try_lock_until(&self, _: Instant) -> Option<std::sync::MutexGuard<'_, T>> {
        Some(self.lock())
    }
}
static WM: OnceLock<Arc<Mutex<WindowManager>>> = OnceLock::new();
mod special {
    pub fn with_canvas_selection<T>(apply: impl FnOnce(Option<(usize, usize)>) -> T) -> T {
        apply(super::case().contains("canvas").then_some((1, 1)))
    }
    pub fn overlays_monitor(_: usize, _: isize) -> bool {
        false
    }
}
mod rules {
    pub fn launcher_allows_transfer(_: super::Window) -> bool {
        !super::case().contains("rule")
    }
    pub fn launcher_allows_new_window(window: super::Window) -> bool {
        launcher_allows_transfer(window)
    }
}
mod quit {
    pub fn requested() -> bool {
        false
    }
}
mod window {
    #[derive(Clone, Copy)]
    pub struct Window {
        pub hwnd: isize,
    }
    impl From<isize> for Window {
        fn from(hwnd: isize) -> Self {
            Self { hwnd }
        }
    }
}
use window::Window;
mod workspace {
    #[derive(Default, Clone, Copy)]
    pub enum WorkspaceLayer {
        #[default]
        Tiling,
        Floating,
    }
}
impl Window {
    fn hwnd(self) -> HWND { HWND(self.hwnd) }
    fn is_visible(self) -> bool {
        self.hwnd != 42
    }
    fn launcher_owns_hidden_window(self, owner: (u32, u32)) -> bool {
        !case().contains("unownedhide") && owner == WindowsApi::window_thread_process_id(self.hwnd)
    }
    fn restore_for_workspace_owner(self, owner: (u32, u32)) {
        assert_eq!(owner, WindowsApi::window_thread_process_id(self.hwnd));
    }
    // NATIVE_CROSS
    fn visible_workspace_owner(self) -> Option<(u32, u32)> {
        (self.hwnd != 11 || PRESENTED.load(SeqCst) != 0)
            .then(|| WindowsApi::window_thread_process_id(self.hwnd))
    }
    fn set_position(self, _: &Rect, _: bool) -> eyre::Result<()> {
        panic!("unowned animated target")
    }
    fn is_focused(self) -> bool {
        FG.load(SeqCst) == self.hwnd
    }
    fn focus(self, _: bool) -> Result<(), ()> {
        FG.store(self.hwnd, SeqCst);
        Ok(())
    }
}
static PHYSICAL: AtomicIsize = AtomicIsize::new(2);
static CHILD_PHYSICAL: AtomicIsize = AtomicIsize::new(1);
static CHILD_TID: AtomicU64 = AtomicU64::new(1);
static INPUT: AtomicU64 = AtomicU64::new(41);
fn exact_window_monitor(h: isize) -> isize {
    if h == 11 { PHYSICAL.load(SeqCst) } else { 2 }
}
fn publish_launcher_membership(_: &WindowManager) {}
#[path = "LANE"]
mod placement_lane;
#[macro_export]
macro_rules! eyre { ($($arg:tt)*) => {format!($($arg)*)} }
#[macro_export]
macro_rules! bail { ($($arg:tt)*) => {return Err(format!($($arg)*))} }
mod eyre {
    pub use crate::{bail, eyre};
    pub type Result<T> = std::result::Result<T, String>;
}
macro_rules! as_ptr {
    ($e:expr) => {
        $e
    };
}
struct SetWindowPosition;
impl SetWindowPosition {
    const NO_ACTIVATE: u32 = 1;
    const NO_SEND_CHANGING: u32 = 2;
    const NO_COPY_BITS: u32 = 4;
    const FRAME_CHANGED: u32 = 8;
    const NO_Z_ORDER: u32 = 16;
}
trait Bits {
    fn bits(self) -> u32;
}
impl Bits for u32 {
    fn bits(self) -> u32 {
        self
    }
}
const HWND_TOP: HWND = HWND(0);
// LAUNCHER_TILE
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
fn area(display: isize) -> Rect {
    Rect {
        left: (display as i32 - 1) * 1200,
        top: 0,
        right: 1200,
        bottom: 900,
    }
}
mod park {
    pub fn is_parked(_: isize) -> bool {
        false
    }
}
static WRITES: AtomicU64 = AtomicU64::new(0);
static OWNER_TID: AtomicU64 = AtomicU64::new(1);
static PRESENTED: AtomicU64 = AtomicU64::new(1);
struct WindowsApi;
impl WindowsApi {
    fn position_window_when_changed(_: isize, _: &Rect, _: bool) -> eyre::Result<()> {
        panic!("unowned tile write")
    }
    // NATIVE_POSITION
    fn window_rect(_: isize) -> eyre::Result<Rect> {
        Ok(Rect {
            left: area(PHYSICAL.load(SeqCst)).left + 100,
            top: 100,
            right: 500,
            bottom: 400,
        })
    }
    fn is_iconic(_: isize) -> bool {
        false
    }
    fn is_zoomed(_: isize) -> bool {
        false
    }
    fn shadow_rect(_: HWND) -> eyre::Result<Rect> {
        if case().contains("inplacewriter") {
            OWNER_TID.store(9, SeqCst);
        }
        if case().contains("shadowinput") {
            INPUT.fetch_add(1, SeqCst);
        }
        if case().contains("writerstale")
            || (case().contains("layoutstale") && WRITES.load(SeqCst) > 0)
        {
            OWNER_TID.store(9, SeqCst);
        }
        Ok(Rect::default())
    }
    fn set_window_pos(h: HWND, r: &Rect, _: HWND, flags: u32) -> eyre::Result<()> {
        assert_eq!((h.0, OWNER_TID.load(SeqCst)), (11, 1));
        assert_ne!(flags & SetWindowPosition::NO_ACTIVATE, 0);
        let n = WRITES.fetch_add(1, SeqCst);
        if case().contains("superseded") {
            INPUT.fetch_add(1, SeqCst);
            return Err("input".into());
        }
        if (case().contains("desterror") && n > 0)
            || case().contains("refused")
            || (case().contains("recover") && n == 0)
        {
            return Err("native refusal".into());
        }
        assert!(r.left >= 1200 && r.left + r.right <= 2400);
        PHYSICAL.store(2, SeqCst);
        Ok(())
    }
    fn launcher_input_tick() -> Option<u32> {
        Some(INPUT.load(SeqCst) as u32)
    }
    fn foreground_window() -> Result<isize, ()> { Ok(FG.load(SeqCst)) }
    fn window_thread_process_id(h: isize) -> (u32, u32) {
        (
            match h { 12 => 11, 41 | 42 => 40, _ => h as u32 },
            if h == 11 {
                OWNER_TID.load(SeqCst) as u32
            } else if h == 40 {
                CHILD_TID.load(SeqCst) as u32
            } else {
                1
            },
        )
    }
    fn activate_launcher_window(h: isize, eligible: impl Fn() -> bool) -> bool {
        if !eligible() {
            return false;
        }
        if case().contains("lateclick") {
            FG.store(99, SeqCst);
        }
        if !eligible() || case().contains("denied") {
            return false;
        }
        FG.store(h, SeqCst);
        true
    }
    fn monitor_from_window(_: isize) -> isize {
        2
    }
}
struct Container {
    locked: bool,
    wins: Vec<Window>,
}
impl Container {
    fn windows(&self) -> &Vec<Window> {
        &self.wins
    }
}
#[derive(Default)]
struct Reveal;
impl Reveal {
    fn is_active(&self) -> bool {
        false
    }
}
#[derive(Default)]
struct Ws {
    launch_identity: WorkspaceRouteIdentity,
    drag_route_identity: WorkspaceRouteIdentity,
    members: Vec<Window>,
    tiles: Vec<Container>,
    floats: std::collections::VecDeque<Window>,
    focus: usize,
    tile: bool,
    monocle_container: Option<()>,
    maximized_window: Option<()>,
    preselected_container_idx: Option<usize>,
    layer: workspace::WorkspaceLayer,
    placement_identity: WorkspaceRouteIdentity,
    resize_dimensions: Vec<Option<Rect>>,
}
impl Ws {
    fn containers(&self) -> &Vec<Container> {
        &self.tiles
    }
    fn floating_windows(&self) -> &std::collections::VecDeque<Window> {
        &self.floats
    }
    fn floating_windows_mut(&mut self) -> &mut std::collections::VecDeque<Window> {
        &mut self.floats
    }
    fn container_idx_for_window(&self, h: isize) -> Option<usize> {
        self.tiles
            .iter()
            .position(|c| c.wins.iter().any(|w| w.hwnd == h))
    }
    fn focused_container_idx(&self) -> usize {
        self.focus
    }
    fn focus_container(&mut self, i: usize) {
        self.focus = i;
    }
    fn remove_container_by_idx(&mut self, i: usize) -> Option<Container> {
        if i < self.resize_dimensions.len() { self.resize_dimensions.remove(i); }
        Some(self.tiles.remove(i))
    }
    fn insert_container_at_idx(&mut self, i: usize, c: Container) {
        self.resize_dimensions.resize(self.tiles.len(), None);
        self.resize_dimensions.insert(i, None);
        self.tiles.insert(i, c);
        self.focus = i;
    }
    fn project_launcher_tile(&self, _: &Container) -> Option<Rect> {
        Some(area(2))
    }
    fn update_launcher_tiles(
        &mut self,
        hwnd: isize,
        owner: (u32, u32),
        consent: &dyn Fn() -> bool,
        staged: Option<Rect>,
    ) -> eyre::Result<()> {
        if case().contains("dstbounce") { assert_eq!(PHYSICAL.swap(1,SeqCst),2); }
        if self.container_idx_for_window(11).is_some() {
            let launcher = Some(LauncherTile {
                hwnd,
                owner,
                consent,
                staged,
                // FIRST_PLAN_FIELD
            });
            if case().contains("desterror") {
                return Err("peer layout refused".into());
            }
            if case().contains("layoutstale") {
                OWNER_TID.store(9, SeqCst);
            }
            let animate = false;
            let mut tile = area(2);
            if case().contains("projectiondrift") {
                tile.left += 1;
            }
            let moves = [(Window::from(11), tile, false)];
            // TILE_WRITES
            if case().contains("unsettled") || case().contains("deferred") {
                PRESENTED.store(0, SeqCst);
            }
            if case().contains("unsettled") {
                return Ok(());
            }
            if case().contains("deferred") {
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(45));
                    if case().contains("newinput") {
                        INPUT.fetch_add(1, SeqCst);
                    }
                    PRESENTED.store(1, SeqCst);
                });
            }
        }
        Ok(())
    }
    fn member_windows(&self) -> impl Iterator<Item = Window> + '_ {
        self.members
            .iter()
            .chain(&self.floats)
            .chain(self.tiles.iter().flat_map(|c| &c.wins))
            .copied()
    }
}
struct Monitor {
    desktop_reveal: Reveal,
    work_area_size: Rect,
    id: isize,
    sel: usize,
    ws: Vec<Ws>,
}
impl Monitor {
    fn update_workspace_globals(&mut self, _: usize, _: usize) {}
    fn focused_workspace_idx(&self) -> usize {
        self.sel
    }
    fn workspaces(&self) -> &Vec<Ws> {
        &self.ws
    }
    fn workspaces_mut(&mut self) -> &mut Vec<Ws> {
        &mut self.ws
    }
}
struct WindowManager {
    desktop_presentation_owners: Option<HashMap<isize, (u32, u32)>>,
    work_area_offset: usize,
    is_paused: bool,
    known_hwnds: HashMap<isize, (usize, usize)>,
    ms: Vec<Monitor>,
    sel: usize,
}
impl WindowManager {
    // LAUNCHER_OBSERVATION
    fn presentation_locations(&self, window: Window) -> impl Iterator<Item = (usize,usize)> + '_ {
        self.ms.iter().enumerate().flat_map(move |(m, monitor)| monitor.ws.iter().enumerate()
            .filter_map(move |(s, ws)| ws.member_windows().any(|member| member.hwnd == window.hwnd).then_some((m,s))))
    }
    fn managed_slot_is_stale(&self, _: Window, (m,s): (usize,usize)) -> bool { self.ms[m].sel != s }
    fn publish_managed_observation(&self, _: WindowManagerEvent, _: bool) -> Result<(), ()> { Ok(()) }
    fn consume_later_foreground(&mut self, original_event: WindowManagerEvent) -> Result<(), ()> {
        let WindowManagerEvent::TopLevelObservation(kind, window, _, activation) = original_event else { panic!("missing native receipt"); };
        let (event, _, existing_workspace_placement) = self.launcher_observation(WindowManagerEvent::FocusChange(kind, window), None);
        assert!(existing_workspace_placement.is_some()); // same still-active grant
        let WindowManagerEvent::FocusChange(_, window) = event else { panic!("already admitted child was offered another Show"); };
        assert_ne!(activation, 0);
        // LAUNCHER_FOCUS_BRANCH
        panic!("an active grant must not invoke the generic native focus/layout path");
    }
    fn update_known_hwnds(&mut self) {
        self.known_hwnds.clear();
        for (i, m) in self.ms.iter().enumerate() {
            for (j, ws) in m.ws.iter().enumerate() {
                for w in ws.member_windows() {
                    self.known_hwnds.insert(w.hwnd, (i, j));
                }
            }
        }
    }
    fn update_focused_workspace_by_monitor_idx(&mut self, _: usize) -> Result<(), ()> {
        if case().contains("bounce") && !case().contains("dstbounce") && WRITES.load(SeqCst) == 1 {
            assert_eq!(PHYSICAL.swap(1, SeqCst), 2, "stage landed on destination");
            if case().contains("freshclick") { INPUT.fetch_add(1, SeqCst); FG.store(99,SeqCst); }
            if case().contains("reused") { OWNER_TID.store(9,SeqCst); }
            if case().contains("oldslot") { self.ms[0].ws[0].drag_route_identity = Default::default(); }
            if case().contains("newslot") { self.ms[1].ws[1].launch_identity = Default::default(); }
            if case().contains("thirdscreen") { PHYSICAL.store(3,SeqCst); }
            if case().contains("additional") { self.ms[1].ws[1].members.push(Window::from(12)); self.update_known_hwnds(); }
        }
        self.ms[0].ws[0].placement_identity = Default::default(); // full source placement
        if case().contains("sourceerror") {
            return Err(());
        }
        Ok(())
    }
    fn monitors(&self) -> &Vec<Monitor> {
        &self.ms
    }
    fn monitors_mut(&mut self) -> &mut Vec<Monitor> {
        &mut self.ms
    }
    fn focused_monitor_idx(&self) -> usize {
        self.sel
    }
    fn focus_existing_monitor(&mut self, i: usize) {
        if self.sel != i {
            EPOCH.fetch_add(1, SeqCst);
        }
        self.sel = i;
    }
    fn perform_reconciliation(&mut self, w: Window, p: (usize, usize)) -> Result<(), ()> {
        assert_eq!(self.known_hwnds.get(&w.hwnd), Some(&p));
        VISITS.fetch_add(1, SeqCst);
        self.sel = p.0;
        self.ms[p.0].sel = p.1;
        Ok(())
    }
}
fn native_device(id: isize) -> Option<String> {
    Some(format!(r"\\?\DISPLAY#{id}"))
}
fn monitor_index(w: &WindowManager, id: isize, d: &str) -> Option<usize> {
    w.ms.iter()
        .position(|m| m.id == id && native_device(id).as_deref() == Some(d))
}
fn location(m: &Monitor, s: usize) -> Option<Location> {
    Some(Location {
        monitor: m.id,
        workspace: m.ws.get(s)?.launch_identity.get()?.get(),
    })
}
fn observe_wm(_: &WindowManager) -> u64 {
    EPOCH.load(SeqCst)
}
fn on_associated_desktop(_: &WindowManager) -> bool {
    true
}
type HANDLE = u32;
type OwnedHandle = u32;
#[derive(PartialEq, Eq, Clone, Copy)]
struct HWND(isize);
const GW_OWNER: u32 = 4;
const GA_ROOT: u32 = 2;
const WAIT_TIMEOUT: u32 = 258;
const SHOW_DEADLINE: Duration = Duration::from_millis(550);
fn raw(h: &u32) -> u32 {
    *h
}
unsafe fn WaitForSingleObject(handle: u32, _: u32) -> u32 {
    if handle == 40 && STARTS.load(SeqCst) > 0 && case().contains("broker") { 0 } else { WAIT_TIMEOUT }
}
unsafe fn GetProcessId(h: u32) -> u32 {
    h
}
fn pid_of(h: HWND) -> u32 {
    WindowsApi::window_thread_process_id(h.0).0
}
unsafe fn GetAncestor(h: HWND, _: u32) -> HWND {
    h
}
unsafe fn GetWindow(_: HWND, _: u32) -> Result<HWND, ()> {
    Err(())
}
struct F {
    hwnd: HWND,
    monitor: isize,
    owner: (u32, u32),
}
fn foreground_witness() -> Option<F> {
    let h = FG.load(SeqCst);
    Some(F {
        hwnd: HWND(h),
        monitor: exact_window_monitor(h),
        owner: (h as u32, 1),
    })
}
fn from_peer(_: &u32, h: isize) -> Option<u32> {
    (h == 7).then_some(11)
}
struct CreationCustody {
    peer: u32,
    job: u32,
}
struct Child;
fn duplicate_child(
    _: &CreationCustody,
    p: u32,
    h: (isize, isize),
    _: u64,
) -> Option<(u32, u32, Child)> {
    assert_eq!((p, h), (21, (5, 6)));
    Some((40, 40, Child))
}
impl Child {
    fn release(self, _: &u32) -> bool {
        assert_eq!(STARTS.fetch_add(1, SeqCst), 0);
        if case().contains("broker") {
            return true; // The new process exits without owning a root; HWND 11 is still on A.
        }
        std::thread::spawn(|| {
            let mut w = WM.get().unwrap().lock();
            if case().contains("aftergrant-focus") {
                w.sel = 0;
                EPOCH.fetch_add(1, SeqCst);
                FG.store(99, SeqCst);
            }
            if case().contains("aftergrant-retire") {
                w.ms[1].sel = 0;
                EPOCH.fetch_add(1, SeqCst);
            }
            assert_eq!(host::placement(&w, 11), None);
            assert_eq!(host::placement(&w, 42), None);
            assert!(w.launcher_observation(WindowManagerEvent::MoveResizeEnd(1, Window::from(40)), None).2.is_none());
            let event = if case().contains("firstactivate") {
                WindowManagerEvent::FocusChange(WinEvent::SystemForeground, Window::from(40))
            } else {
                WindowManagerEvent::Show(WinEvent::ObjectShow, Window::from(40))
            };
            if case().contains("afteruncloak") {
                // The WM computes placement before its legacy Uncloak-ignore branch.
                let (_, _, uncloak) = w.launcher_observation(WindowManagerEvent::Uncloak(1, Window::from(40)), None);
                assert_eq!(uncloak.map(|(pair, _)| pair), Some((1, 1)));
                // No membership was inserted during that turn.
                assert!(!w.known_hwnds.contains_key(&40));
                if case().contains("locked") { w.ms[1].ws[1].tiles[0].locked = true; }
            }
            let (observed, first_show, placement) = w.launcher_observation(event, None);
            if case().contains("afteruncloak-locked") {
                assert!(placement.is_none(), "a later Show reused eligibility after a container lock");
                w.ms[1].ws[1].tiles[0].locked = false;
                assert!(host::placement(&w, 41).is_none(), "a sibling inherited the failed grant");
                assert!(host::placement(&w, 40).is_none(), "a spent grant revived after unlock");
            }
            if case().contains("firstactivate") {
                assert!(matches!(observed, WindowManagerEvent::Show(WinEvent::SystemForeground, Window{hwnd:40})));
                assert_eq!(first_show, Some((40,1)));
            }
            let route = placement.map(|(pair, _)| pair);
            assert_eq!(host::placement(&w, 41), None);
            let (i, slot) = route.filter(|_| !case().contains("rule")).unwrap_or((0, w.ms[0].sel));
            w.known_hwnds.insert(40, (i, slot));
            w.ms[i].ws[slot].members.push(Window::from(40));
            if !case().contains("wronggeometry") {
                CHILD_PHYSICAL.store(w.ms[i].id, SeqCst);
            }
            if case().contains("showthenfg") {
                assert_eq!(w.sel, 0, "background Show moved the model");
                assert_eq!(w.known_hwnds.get(&40), Some(&(1, 1)));
                assert!(!desktop_reveal::managed_presentation());
                FG.store(40, SeqCst);
                if case().contains("oldowner") { CHILD_TID.store(99, SeqCst); }
                let foreground = observe_top_level(WindowManagerEvent::FocusChange(WinEvent::SystemForeground, Window::from(40)), 0, 5, || 5);
                CHILD_TID.store(1, SeqCst);
                if case().contains("changedfg") { FG.store(99, SeqCst); }
                if case().contains("oldroute") { desktop_reveal::route_changed(); }
                let native_before = FG.load(SeqCst);
                w.consume_later_foreground(foreground).unwrap();
                assert_eq!(w.sel, usize::from(case().ends_with("showthenfg")), "exact foreground after its Show was dropped or stale evidence changed the route");
                assert_eq!(FG.load(SeqCst), native_before, "launcher reconciled through native activation");
                assert_eq!(w.known_hwnds.get(&40), Some(&(1, 1)));
            }
            if case().contains("failedtile") {
                host::placement_failed(40, (40, 1));
            }
            if case().contains("secondroot") {
                w.known_hwnds.insert(41, (1, 1));
                w.ms[1].ws[1].members.push(Window::from(41));
            }
        });
        true
    }
}
struct NativeBool(bool);
impl NativeBool { fn as_bool(self) -> bool { self.0 } }
const MONITOR_DEFAULTTONULL: u32 = 0;
unsafe fn IsWindowVisible(h: HWND) -> NativeBool { NativeBool(Window::from(h.0).is_visible()) }
unsafe fn MonitorFromWindow(h: HWND, _: u32) -> HWND {
    HWND(if h.0 == 40 { CHILD_PHYSICAL.load(SeqCst) } else { exact_window_monitor(h.0) })
}
// WINDOW_MATCHES_SLOT
fn reply(_: u32, s: &str) -> bool {
    if case().contains("loss") && matches!(s, "launched\n" | "visited\n") {
        return false;
    }
    print!("{s}");
    std::io::stdout().flush().unwrap();
    true
}
fn receive_line(_: u32, _: Instant) -> Option<String> {
    let mut s = String::new();
    if std::io::stdin().read_line(&mut s).ok()? == 0 {
        return None;
    }
    if s == "release\n" {
        let c = case();
        let mut wm = WM.get().unwrap().lock();
        if c.contains("inputturn") {
            INPUT.fetch_add(1, SeqCst);
        }
        if c.contains("ledgerturn") {
            wm.desktop_presentation_owners
                .as_mut()
                .unwrap()
                .insert(11, (11, 8));
        }
        if c.contains("navigate") {
            EPOCH.fetch_add(1, SeqCst);
        }
        if c.contains("retire") && !c.contains("aftergrant") {
            wm.ms[1].ws[1].launch_identity = WorkspaceRouteIdentity::default();
            wm.ms[1].ws[1].launch_identity.capture();
        }
        if c.contains("ambiguous") {
            wm.known_hwnds.insert(12, (1, 0));
            wm.ms[1].ws[0].members.push(Window::from(12));
        }
        if c.contains("unplug") {
            wm.ms[1].id = 9;
        }
        if c.contains("foreground") {
            FG.store(99, SeqCst);
        }
        if c.contains("replace") {
            wm.ms[1].ws[0].drag_route_identity = WorkspaceRouteIdentity::default();
        }
    }
    Some(s)
}
mod host {
    use super::*;
    #[path = "OPEN_MODULE"]
    pub(super) mod open;
    pub(super) fn placement(w: &WindowManager, h: isize) -> Option<ExistingWorkspacePlacement> {
        open::initial_placement(w, h)
    }
    pub(super) fn placement_failed(h: isize, owner: (u32, u32)) {
        open::placement_failed(h, owner);
    }
    pub(super) fn run() {
        let mut ms: Vec<_> = (1..=2)
            .map(|id| Monitor {
                id,
                desktop_reveal: Reveal,
                work_area_size: area(id),
                sel: (id == 2) as usize,
                ws: vec![Ws::default(), Ws::default()],
            })
            .collect();
        let prior = if case().contains("alreadyhere") {
            (1, 1)
        } else if case().contains("cross") {
            (0, 0)
        } else {
            (1, 0)
        };
        for m in &mut ms {
            for w in &mut m.ws {
                w.tile = true;
            }
        }
        PHYSICAL.store((prior.0 + 1) as isize, SeqCst);
        let group = |h| Container {
            locked: false,
            wins: vec![Window::from(h)],
        };
        let src = &mut ms[prior.0].ws[prior.1];
        src.tiles.push(group(81));
        if case().contains("float") {
            src.floats.push_back(Window::from(11));
        } else {
            let mut tile = group(if case().contains("tray") { 84 } else { 11 });
            if case().contains("stack") {
                tile.wins.push(Window::from(83));
            }
            src.tiles.push(tile);
        }
        src.resize_dimensions = vec![Some(area(1)); src.tiles.len()];
        let owed = src.placement_identity.capture();
        ms[1].ws[1].tiles.push(group(82));
        let s = receive_line(0, Instant::now());
        if s.is_none() {
            assert!(
                case().contains("unknown")
                    || case().contains("normal")
                    || case().contains("offline")
            );
            eprintln!("starts=0 visits=0 child=None no-wire");
            return;
        }
        let s = s.unwrap();
        let (fg, req) = policy::open_request(&s).expect("shipping client header");
        assert_eq!(
            (fg, req.monitor, req.click_tick, req.job, req.done),
            (21, 2, 101, 3, 4)
        );
        assert_eq!(Some(&req.device), native_device(2).as_ref());
        ms[1].ws[1].launch_identity.capture();
        let origin = location(&ms[1], 1).unwrap();
        let wm = Arc::new(Mutex::new(WindowManager {
            is_paused: false,
            work_area_offset: 0,
            desktop_presentation_owners: Some(HashMap::from([(
                11,
                if case().contains("owner") {
                    (31, 1)
                } else {
                    (11, 1)
                },
            )])),
            known_hwnds: HashMap::from([(11, prior)]),
            ms,
            sel: 0,
        }));
        wm.lock().update_known_hwnds();
        WM.set(wm.clone()).ok().unwrap();
        reply(0, "observed\n");
        let unlock = case()
            .contains("busy")
            .then(|| placement_lane::reserve(11, true, || {}));
        open::serve(
            0,
            &wm,
            open::Target {
                origin,
                navigation: 1,
                device: req.device.into(),
                launcher: fg,
                parent: 21,
            },
            CreationCustody { peer: 21, job: 3 },
            0,
            Instant::now() + Duration::from_secs(2),
        );
        if case().contains("freshlaunch") {
            assert_eq!((wm.lock().known_hwnds[&11],PHYSICAL.load(SeqCst),WRITES.load(SeqCst),FG.load(SeqCst)),(prior,1,1,21));
            let next = receive_line(0,Instant::now()).unwrap();
            let (launcher,req) = policy::open_request(&next).unwrap();
            assert_eq!((launcher,req.click_tick),(21,102));
            INPUT.fetch_add(1, SeqCst); // separately observed user invocation on same workspace
            reply(0,"observed\n");
            open::serve(0,&wm,open::Target{origin,navigation:1,device:req.device.into(),launcher,parent:21},
                CreationCustody{peer:21,job:3},0,Instant::now()+Duration::from_secs(2));
            assert_eq!((wm.lock().known_hwnds[&11],PHYSICAL.load(SeqCst),WRITES.load(SeqCst),FG.load(SeqCst)),((1,1),2,2,11));
        }
        if let Some(unlock) = unlock {
            unlock();
            placement_lane::completion(11)
                .recv_timeout(Duration::from_millis(500))
                .unwrap();
            assert_eq!(WRITES.load(SeqCst), 0);
        }
        if case().contains("inplacewriter") {
            assert_eq!((WRITES.load(SeqCst), FG.load(SeqCst)), (0, 21));
        }
        if case().contains("projectiondrift") {
            assert_eq!((WRITES.load(SeqCst), FG.load(SeqCst)), (1, 21));
        }
        if case().contains("no-second-write") {
            assert_eq!(WRITES.load(SeqCst), 1);
        }
        if case().contains("layoutstale") {
            assert_eq!((WRITES.load(SeqCst), FG.load(SeqCst)), (1, 21));
        }
        if STARTS.load(SeqCst) > 0 && !case().contains("broker") {
            let until = Instant::now() + Duration::from_secs(1);
            while !wm.lock().known_hwnds.contains_key(&40) {
                assert!(Instant::now() < until);
                std::thread::yield_now();
            }
        }
        let w = wm.lock();
        let moved = case().contains("xfer");
        if case().contains("recover") {
            assert_eq!(WRITES.load(SeqCst), 2);
        }
        if case().contains("refused") {
            assert_eq!(WRITES.load(SeqCst), 2);
        }
        if case().contains("writerstale") {
            assert_eq!(WRITES.load(SeqCst), 0);
        }
        if case().contains("superseded") {
            assert_eq!(WRITES.load(SeqCst), 1);
        }
        if case().contains("sourceerror") || case().contains("desterror") {
            assert_eq!(FG.load(SeqCst), 21);
        }
        if case().contains("bounce") && !case().contains("freshlaunch") {
            assert_eq!(WRITES.load(SeqCst), 1, "no positioning replay on rollback");
            let refused = ["reused","additional","oldslot","newslot","thirdscreen"].iter().any(|k| case().contains(k));
            assert_eq!(w.known_hwnds[&11], if refused {(1,1)} else {prior});
            assert_eq!(PHYSICAL.load(SeqCst),if case().contains("thirdscreen") {3} else {1});
            if case().contains("oldslot") { assert!(w.ms[0].ws[0].placement_identity.get().is_none()); }
            assert_eq!(FG.load(SeqCst),if case().contains("freshclick") {99} else {21});
            if !refused { let src = &w.ms[prior.0].ws[prior.1]; assert_eq!(src.placement_identity.get(),owed); assert_eq!(src.resize_dimensions,vec![Some(area(1));src.tiles.len()]); }
        }
        if !moved && case().contains("cross") && !case().contains("freshclick") && !case().contains("showthenfg") {
            assert_eq!(FG.load(SeqCst), if case().contains("aftergrant-focus") { 99 } else { 21 });
        }
        if case().contains("cross") && !case().contains("bounce") {
            assert_eq!(PHYSICAL.load(SeqCst), if moved { 2 } else { 1 });
        }
        let expected = if moved { (1, 1) } else { prior };
        assert_eq!(
            w.known_hwnds.get(&11).copied(),
            (!case().contains("tray")).then_some(expected)
        );
        assert_eq!(w.known_hwnds[&81], prior);
        assert_eq!(w.known_hwnds[&82], (1, 1));
        if case().contains("stack") {
            assert_eq!(w.known_hwnds[&83], prior);
        }
        for (i, m) in w.ms.iter().enumerate() {
            for (j, ws) in m.ws.iter().enumerate() {
                for (h, pair) in [(11, expected), (81, prior), (82, (1, 1))] {
                    assert_eq!(
                        ws.member_windows().filter(|v| v.hwnd == h).count(),
                        usize::from(pair == (i, j) && !(h == 11 && case().contains("tray")))
                    );
                }
            }
        }
        assert_eq!(w.ms[1].ws.len(), 2);
        assert!(open::initial_placement(&w, 40).is_none());
        eprintln!(
            "starts={} visits={} current={}:{} child={:?} foreground={} target={:?} child_display={} physical={} writes={}",
            STARTS.load(SeqCst),
            VISITS.load(SeqCst),
            w.sel,
            w.ms[1].sel,
            w.known_hwnds.get(&40),
            FG.load(SeqCst),
            w.known_hwnds.get(&11),
            CHILD_PHYSICAL.load(SeqCst),
            PHYSICAL.load(SeqCst),
            WRITES.load(SeqCst)
        );
    }
}
use host::open;
fn main() {
    host::run();
}
