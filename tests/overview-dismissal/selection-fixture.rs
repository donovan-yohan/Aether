// Generated with shipping close, selection, monitor-load and workspace-restore bodies.
#![allow(dead_code, unused_variables, unused_mut, non_snake_case, unused_imports)]
extern crate self as eyre;
extern crate self as tracing;
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc, Mutex as StdMutex, MutexGuard,
        atomic::{AtomicIsize, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, ()>;
macro_rules! quiet {
    ($($t:tt)*) => {};
}
macro_rules! bail { ($($t:tt)*) => { return Err(()) }; }
pub(crate) use bail;
pub(crate) use quiet as info;
pub(crate) use quiet as trace;
pub(crate) use quiet as warn;
pub(crate) use quiet as error;
trait OptionExt<T> {
    fn ok_or_eyre(self, _: &str) -> Result<T>;
}
impl<T> OptionExt<T> for Option<T> {
    fn ok_or_eyre(self, _: &str) -> Result<T> {
        self.ok_or(())
    }
}
thread_local! {
    static FG: Arc<AtomicIsize> = Arc::new(AtomicIsize::new(31));
    static ATTEMPTS: RefCell<Vec<isize>> = const { RefCell::new(vec![]) };
    static RESTORES: RefCell<Vec<isize>> = const { RefCell::new(vec![]) };
    static REPLACE_ON_CLICK: Cell<bool> = const { Cell::new(false) };
    static REPLACED: Cell<bool> = const { Cell::new(false) };
    static DEFER_LAYOUT: Cell<bool> = const { Cell::new(false) };
    static NUMBERED: Cell<bool> = const { Cell::new(false) };
    static ZOOM_MESSAGE: Cell<isize> = const { Cell::new(0) };
    static START_MONITOR: Cell<usize> = const { Cell::new(0) };
    static PUBLISHED: RefCell<Vec<(usize,usize)>> = const { RefCell::new(vec![]) };
    static LAYOUTS: Cell<usize> = const { Cell::new(0) };
    static DURING_WALLPAPER: Cell<isize> = const { Cell::new(0) };
    static WALLPAPER: Cell<usize> = const { Cell::new(0) };
    static PUMP_ACK: RefCell<Option<mpsc::Sender<()>>> = const { RefCell::new(None) };
    static POSTED: Arc<AtomicIsize> = Arc::new(AtomicIsize::new(0));
    static CANCEL_AT_LOCK: Cell<bool> = const { Cell::new(false) };
    static AFTER_FIRST_HIDE: Cell<isize> = const { Cell::new(0) };
    static CANCEL_ON_RESTORE: Cell<bool> = const { Cell::new(false) };
    static REFUSE_SLOT: Cell<bool> = const { Cell::new(false) };
    static REVERSE: Cell<bool> = const { Cell::new(false) };
    static POSITIONS: RefCell<std::collections::BTreeMap<isize, (i32,i32)>> = Default::default();
    static SHOWN: Cell<(isize,usize)> = const { Cell::new((1,0)) };
    static SLIDES: Cell<usize> = const { Cell::new(0) };
    static EMPTY: Cell<bool> = const { Cell::new(false) };
    static CENTERED: Cell<usize> = const { Cell::new(0) };
    static EXTERNAL: Cell<isize> = const { Cell::new(88) };
    static MAXIMIZED: Cell<bool> = const { Cell::new(false) };
    static DURING_RESTORE: Cell<bool> = const { Cell::new(false) };
    static WM: RefCell<Option<Arc<Mutex<WindowManager>>>> = const { RefCell::new(None) };
    static QUEUED: Cell<Option<SocketMessage>> = const { Cell::new(None) };
    static WAITING: RefCell<Option<mpsc::Sender<()>>> = const { RefCell::new(None) };
}
enum Input { Cancel }
static INPUT: Mutex<Vec<Input>> = Mutex(StdMutex::new(vec![]));
struct Surface { ready: bool }
static EDIT_SURFACE: Mutex<Surface> = Mutex(StdMutex::new(Surface { ready: false }));
const WM_CLOSE: isize = 1;
const WM_DISPLAYCHANGE: isize = 2;
const WM_DESTROY: isize = 3;
struct LRESULT(isize);
fn pump() {
    let message = POSTED.with(|p| p.swap(0, Ordering::SeqCst));
    if message == 0 { return; }
    match message {
        /*CANCEL_MESSAGE*/
        _ => LRESULT(0),
    };
    if let Some(ack) = PUMP_ACK.take() { ack.send(()).unwrap(); }
}
#[derive(Default)]
struct Mutex<T>(StdMutex<T>);
impl<T> Mutex<T> {
    fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
    fn try_lock_for(&self, timeout: Duration) -> Option<MutexGuard<'_, T>> {
        if let Some(signal) = WAITING.take() {
            assert!(self.0.try_lock().is_err(), "the consumer must encounter the held lock");
            signal.send(()).unwrap();
        }
        // Simulate parking_lot's bounded wait: the overview thread, not the WM
        // holder, has to pump a message posted while this mutex is held.
        let end = Instant::now() + timeout;
        loop {
            if let Ok(guard) = self.0.try_lock() { return Some(guard); }
            if Instant::now() >= end { return None; }
            std::thread::yield_now();
        }
    }
}
fn fg() -> isize {
    FG.with(|v| v.load(Ordering::SeqCst))
}
fn activate(hwnd: isize) {
    ATTEMPTS.with_borrow_mut(|v| v.push(hwnd));
    FG.with(|v| v.store(hwnd, Ordering::SeqCst));
}
struct HWND(isize);
trait NativeBool {
    fn as_bool(self) -> bool;
}
impl NativeBool for bool {
    fn as_bool(self) -> bool {
        self
    }
}
unsafe fn SetForegroundWindow(h: HWND) -> bool {
    activate(h.0);
    true
}
struct WindowsApi;
impl WindowsApi {
    fn reserve_park_placement(
        h: isize, owner: (u32,u32), _: bool, _: bool,
        write: impl FnOnce(&dyn Fn(i32,i32) -> Result<()>) -> Result<()>, fail: impl FnOnce(),
    ) -> impl FnOnce() {
        move || {
            if Self::window_thread_process_id(h) != owner || write(&|x,y| {
                POSITIONS.with_borrow_mut(|p| p.insert(h,(x,y)));
                Ok(())
            }).is_err() { fail(); }
        }
    }
    fn foreground_window() -> Result<isize> {
        Ok(fg())
    }
    fn window_thread_process_id(h: isize) -> (u32, u32) {
        (if h == 22 && REPLACED.get() { 2 } else { 1 }, h as u32)
    }
    fn window_rect(_: isize) -> Result<()> {
        Ok(())
    }
    fn center_cursor_in_rect(_: &()) -> Result<()> {
        CENTERED.update(|n| n + 1);
        Ok(())
    }
    fn raise_and_focus_window(h: isize) -> Result<()> {
        activate(h);
        Ok(())
    }
    fn desktop_window() -> Result<isize> {
        Ok(77)
    }
}
mod border_manager { pub fn send_notification(_: Option<isize>) {} }
mod transparency_manager { pub fn send_notification() {} }
mod stackbar_manager { pub fn send_notification() {} }
// Execute the real park/unpark ledger and origin callbacks. The native placement
// leaf writes an observable rectangle; it cannot activate and it never invents an inverse.
mod park {
    use super::{HWND, Mutex, WindowsApi, POSITIONS};
    use std::{collections::HashMap, sync::{Arc, LazyLock}};
    /*PARK_TYPES*/
    static PARKED: LazyLock<Mutex<HashMap<isize, ParkState>>> = LazyLock::new(Default::default);
    pub(super) fn reset() { PARKED.lock().clear(); }
    fn save() {} // no crash-recovery file in this fixture
    #[derive(Default)] struct RECT { left: i32, top: i32 }
    unsafe fn GetWindowRect(h: HWND, r: &mut RECT) -> super::Result<()> {
        (r.left, r.top) = POSITIONS.with_borrow(|p| p[&h.0]);
        Ok(())
    }
    /*PARK*/
}
fn origin(h: isize) -> (i32, i32) { (h as i32 * 10, h as i32) }
fn assert_parked(hidden: &[isize]) {
    for h in [11,12,13,21,22,41] {
        let parked = h == 13 || hidden.contains(&h);
        assert_eq!(park::is_parked(h), parked, "park ticket for {h}");
        assert_eq!(POSITIONS.with_borrow(|p| p[&h]), if parked { (-24000,-24000) } else { origin(h) }, "window origin for {h}");
    }
}
mod quit {
    pub(super) fn requested() -> bool {
        false
    }
}
fn current_virtual_desktop() -> Option<u64> {
    None
}
mod window_manager { pub fn may_warp_cursor() -> bool { true } }
mod hypr {
    pub mod game_mode {
        pub fn follow_workspace(_: &mut crate::WindowManager, _: (usize, usize)) {}
    }
    pub(crate) fn numbered_workspaces() -> bool {
        super::NUMBERED.get()
    }
    pub(crate) mod special {
        pub fn ordinary_focus_requested() {}
    }
    #[cfg(old_selection)]
    pub mod ipc {
        pub(crate) fn with_overview_wm(
            apply: impl FnOnce(&mut super::super::WindowManager) -> bool,
        ) -> bool {
            use super::super::*;
            let wm = WM.with_borrow(|v| v.clone().unwrap());
            let mut wm = wm.try_lock_for(Duration::from_secs(1)).unwrap();
            !wm.is_paused && super::numbered_workspaces() && apply(&mut wm)
        }
    }
}
#[derive(Clone, Copy)]
struct Route;
impl Route {
    fn resolve_live(&self, _: &WindowManager, _: bool) -> Option<(usize, usize)> {
        Some((0, usize::from(!REVERSE.get())))
    }
}
type WorkspaceRoute = Route;
#[derive(Clone, Copy)]
struct Window {
    hwnd: isize,
}
impl From<isize> for Window { fn from(hwnd: isize) -> Self { Self { hwnd } } }
impl Window {
    /*WINDOW_FOCUS*/
    fn restore_for_workspace_owner(self, owner: (u32, u32)) {
        if let Some(run) = park::reserve_unpark_for_owner(self.hwnd, true, Some(owner)).unwrap() {
            run();
        }
    }
    fn maximize(self) {
        activate(self.hwnd);
    }
    fn hide(self) {
        park::park(self.hwnd);
        if self.hwnd == 11 {
            match AFTER_FIRST_HIDE.get() {
                -1 => POSTED.with(|p| p.store(1, Ordering::SeqCst)),
                12 => FG.with(|v| v.store(12, Ordering::SeqCst)),
                _ => {}
            }
        }
    }
    fn restore(self) {
        park::unpark(self.hwnd);
        RESTORES.with_borrow_mut(|v| v.push(self.hwnd));
        if CANCEL_ON_RESTORE.get() { POSTED.with(|p| p.store(1, Ordering::SeqCst)); }
        if DURING_RESTORE.get() {
            FG.with(|v| v.store(EXTERNAL.get(), Ordering::SeqCst));
        }
    }
    fn visible_workspace_owner(self) -> Option<(u32, u32)> {
        (!park::is_parked(self.hwnd)).then(|| WindowsApi::window_thread_process_id(self.hwnd))
    }
}
struct Container(Window);
impl Container {
    /*CONTAINER_HIDE*/
    fn windows(&self) -> &[Window] { std::slice::from_ref(&self.0) }
    fn focused_window(&self) -> Option<&Window> {
        Some(&self.0)
    }
    fn focus_window(&mut self, _: usize) {}
    fn focused_window_idx(&self) -> usize {
        0
    }
}
enum WorkspaceLayer {
    Tiling,
}
type Wallpaper = ();
struct Workspace {
    tiles: Vec<Container>,
    monocle_container: Option<Container>,
    maximized_window: Option<Window>,
    layer: WorkspaceLayer,
    placement_identity: Cell<Option<u64>>,
}
impl Workspace {
    fn tiles(ids: &[isize]) -> Self {
        Self {
            tiles: ids.iter().map(|&hwnd| Container(Window { hwnd })).collect(),
            monocle_container: None,
            maximized_window: None,
            layer: WorkspaceLayer::Tiling,
            placement_identity: Cell::default(),
        }
    }
    fn contains_window(&self, h: isize) -> bool {
        self.tiles.iter().any(|c| c.0.hwnd == h)
    }
    fn containers_mut(&mut self) -> &mut Vec<Container> {
        &mut self.tiles
    }
    fn containers(&self) -> &[Container] {
        &self.tiles
    }
    fn floating_windows(&self) -> &[Window] {
        &[]
    }
    fn focused_floating_window(&self) -> Option<&Window> {
        None
    }
    fn focused_container_mut(&mut self) -> Option<&mut Container> {
        self.tiles.first_mut()
    }
    fn focused_container_idx(&self) -> usize {
        0
    }
    fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
    fn floating_windows_mut(&mut self) -> &mut [Window] { &mut [] }
    /*WS_HIDE*/
    /*MEMBERS*/
    fn apply_wallpaper(&self, _: isize, _: &Option<Wallpaper>) -> Result<()> {
        WALLPAPER.update(|v| v+1);
        match DURING_WALLPAPER.get() {
            -1 => POSTED.with(|p| p.store(WM_CLOSE, Ordering::SeqCst)),
            21 => FG.with(|v| v.store(21, Ordering::SeqCst)),
            _ => {}
        }
        Ok(())
    }
    fn update_inner(&mut self, animate: bool, _: Option<()>, _: bool, launcher: Option<()>) -> Result<bool> {
        assert!(launcher.is_none(), "overview selection must not request launcher placement");
        if DEFER_LAYOUT.get() { return Ok(false); }
        LAYOUTS.update(|v| v+1);
        if animate { SLIDES.update(|v| v + 1); }
        if let Some(w) = self.maximized_window { w.maximize(); }
        Ok(true)
    }
    /*DIRECT_LAYOUT*/
    /*RESTORE*/
}
mod animation {
    pub fn suppress_movement_animations_after_workspace_switch() {}
    pub mod workspace {
        pub(crate) fn workspace_shown_immediately(m: isize, w: usize) { crate::SHOWN.set((m,w)); }
        pub(crate) fn workspace_shown(_: isize, _: (), _: &[crate::Workspace], _: usize) { crate::SLIDES.update(|v| v + 1); }
    }
}
struct Monitor {
    id: isize,
    work_area_size: (),
    wallpaper: Option<Wallpaper>,
    selected: usize,
    last_focused_workspace: Option<usize>,
    spaces: Vec<Workspace>,
}
impl Monitor {
    fn focused_workspace_idx(&self) -> usize {
        self.selected
    }
    fn focused_workspace(&self) -> Option<&Workspace> { self.spaces.get(self.selected) }
    fn update_workspace_globals(&mut self, _: usize, _: ()) {}
    fn workspaces(&self) -> &[Workspace] {
        &self.spaces
    }
    fn workspaces_mut(&mut self) -> &mut [Workspace] {
        &mut self.spaces
    }
    fn focus_workspace(&mut self, w: usize) -> Result<()> {
        if REFUSE_SLOT.get() { return Err(()); }
        if self.selected != w { self.last_focused_workspace = Some(self.selected); }
        self.selected = w;
        Ok(())
    }
    fn update_focused_workspace(&mut self, _: ()) -> Result<()> {
        let space = &mut self.spaces[self.selected];
        let first_plan: Option<()> = None;
        if space.monocle_container.is_some() {} /*MAXIMIZED_LAYOUT*/
        Ok(())
    }
    /*MONITOR_LOAD*/
}
struct FollowUps;
impl FollowUps { fn configuring(&self) -> bool { false } }
fn admit_lifecycle_command(_: &mut WindowManager, _: &SocketMessage) -> Result<()> { Ok(()) }
struct WindowManager {
    follow_ups: FollowUps,
    is_paused: bool,
    virtual_desktop_id: Option<u64>,
    work_area_offset: (),
    mouse_follows_focus: bool,
    monitors: [Monitor; 2],
    focused_monitor: usize,
}
impl WindowManager {
    fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }
    fn monitors_mut(&mut self) -> &mut [Monitor] {
        &mut self.monitors
    }
    fn focused_monitor_idx(&self) -> usize {
        self.focused_monitor
    }
    fn focused_monitor_mut(&mut self) -> Option<&mut Monitor> {
        self.monitors.get_mut(self.focused_monitor)
    }
    fn focused_workspace_idx(&self) -> Result<usize> {
        Ok(self.monitors[0].selected)
    }
    fn focus_existing_monitor(&mut self, m: usize) { self.focus_monitor(m).unwrap(); }
    fn focus_monitor(&mut self, m: usize) -> Result<()> {
        assert!(m < self.monitors.len());
        self.focused_monitor = m;
        Ok(())
    }
    fn tidy_dynamic_workspaces(&mut self) {}
    fn publish_selected_workspace(&self) {
        PUBLISHED.with_borrow_mut(|v| v.push((self.focused_monitor, self.monitors[self.focused_monitor].selected)));
    }
    fn update_known_hwnds(&mut self) {}
    fn focused_workspace(&self) -> Result<&Workspace> {
        Ok(&self.monitors[0].spaces[self.monitors[0].selected])
    }
    fn update_focused_workspace(&mut self, follow: bool, trigger: bool) -> Result<()> {
        assert!(!follow && trigger); // the normal load's tail; all fixture stacks are singletons
        self.monitors[0].update_focused_workspace(())?;
        /*EMPTY_ACTIVATION*/
        Ok(())
    }
    /*WM_SWITCH*/
    fn process_command_from(&mut self, message: SocketMessage, stream: impl std::io::Write,
                            _: Option<()>, _: Option<()>, _: ()) -> Result<()> {
        self.process_command(message, stream)
    }
    fn process_command(&mut self, message: SocketMessage, _: impl std::io::Write) -> Result<()> {
        match message {
            /*OLD_COMMAND*/ _ => unreachable!(),
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
enum SocketMessage {
    CompleteConfiguration,
    FocusMonitorWorkspaceNumber(usize, usize),
    TogglePause,
    State,
    GlobalState,
    Stop,
}
fn send(message: &SocketMessage) -> bool {
    QUEUED.set(Some(*message));
    true
}
static LATEST_WORKSPACE_FOCUS: AtomicU64 = AtomicU64::new(0);
static LATEST_OTHER_COMMAND: AtomicU64 = AtomicU64::new(0);
fn drain(wm: &Mutex<WindowManager>) -> Result<()> {
    let mut stream = std::io::sink();
    while let Some(message) = QUEUED.take() {
        let workspace_focus = Some(1);
        /*SOCKET_CONSUMER*/
    }
    Ok(())
}
#[derive(Clone, Copy)]
struct Card {
    focused: Option<isize>,
    numbered_selection: Option<Route>,
}

struct View {
    numbered: bool,
    focused: bool,
    focused_workspace: usize,
    workspaces: Vec<Card>,
}
struct Screen {
    overlay: isize,
    zoom_into: usize,
    view: View,
}
fn animate(_: &[Screen], opening: bool) {
    if !opening && ZOOM_MESSAGE.get() != 0 {
        POSTED.with(|p| p.store(ZOOM_MESSAGE.get(), Ordering::SeqCst));
        pump(); // closing animation dispatches onto the overview thread
    }
}
/*GUARDS*/
/*SELECT*/
fn choose(wm: &Mutex<WindowManager>, numbered: bool, window: Option<isize>) {
    let mut screens = vec![Screen {
        overlay: 31,
        zoom_into: 0,
        view: View {
            numbered,
            focused: true,
            focused_workspace: 0,
            workspaces: vec![
                Card { focused: Some(11), numbered_selection: None },
                Card { focused: (!EMPTY.get()).then_some(21), numbered_selection: Some(Route) },
            ],
        },
    }];
    #[cfg(snapshot_owner)]
    let window = window.map(|h| (h, WindowsApi::window_thread_process_id(h)));
    let mut chosen = Some((0usize, 1usize, window));
    REPLACED.set(REPLACE_ON_CLICK.get());
    let previous = if START_MONITOR.get() == 1 { 41 } else { 11 };
    let return_to = Some((previous, WindowsApi::window_thread_process_id(previous)));
    /*CLOSE*/
}
fn scenario(
    numbered: bool,
    clicked: Option<isize>,
    switch_at_lock: bool,
    switch_at_restore: bool,
) -> (usize, isize, Vec<isize>, Vec<isize>) {
    REPLACED.set(false);
    NUMBERED.set(numbered);
    DURING_RESTORE.set(switch_at_restore);
    let wm = Arc::new(Mutex(StdMutex::new(WindowManager {
        follow_ups: FollowUps,
        is_paused: false,
        virtual_desktop_id: None,
        mouse_follows_focus: true,
        work_area_offset: (),
        focused_monitor: START_MONITOR.get(),
        monitors: [Monitor {
            id: 1,
            work_area_size: (),
            wallpaper: None,
            selected: 0,
            last_focused_workspace: None,
            spaces: vec![Workspace::tiles(&[11, 12, 13]), Workspace::tiles(&[21, 22])],
        }, Monitor { id: 2, work_area_size: (), wallpaper: None, selected: 0, last_focused_workspace: None, spaces: vec![Workspace::tiles(&[41])] }],
    })));
    if MAXIMIZED.get() {
        wm.0.lock().unwrap().monitors[0].spaces[1].maximized_window = Some(Window { hwnd: 22 });
    }
    if EMPTY.get() {
        wm.0.lock().unwrap().monitors[0].spaces[1] = Workspace::tiles(&[]);
    }
    if REVERSE.get() {
        let mut model = wm.0.lock().unwrap();
        model.monitors[0].spaces.reverse();
        model.monitors[0].selected = 1;
    }
    park::reset();
    POSITIONS.with_borrow_mut(|p| *p = [11,12,13,21,22,41].map(|h| (h, origin(h))).into());
    for h in [13,21,22] { park::park(h); } // 13 was already offscreen on the outgoing route
    assert_parked(&[21,22]);
    POSTED.with(|p| p.store(0, Ordering::SeqCst));
    INPUT.lock().clear();
    WALLPAPER.set(0);
    LAYOUTS.set(0);
    PUBLISHED.take();
    SLIDES.set(0);
    SHOWN.set((1,usize::from(REVERSE.get())));
    WM.set(Some(wm.clone()));
    FG.with(|f| f.store(31, Ordering::SeqCst));
    ATTEMPTS.take();
    RESTORES.take();
    CENTERED.set(0);
    std::thread::scope(|scope| {
        let (waiting, apply) = mpsc::channel();
        let (locked, ready) = mpsc::channel();
        if switch_at_lock {
            WAITING.set(Some(waiting));
            let wm = &wm;
            let fg = FG.with(Clone::clone);
            let posted = POSTED.with(Clone::clone);
            let cancel = CANCEL_AT_LOCK.get();
            let (ack, pumped) = mpsc::channel();
            if cancel { PUMP_ACK.set(Some(ack)); }
            scope.spawn(move || {
                let _guard = wm.0.lock().unwrap();
                locked.send(()).unwrap();
                apply.recv_timeout(Duration::from_secs(3)).unwrap();
                if cancel {
                    posted.store(WM_DISPLAYCHANGE, Ordering::SeqCst);
                    pumped.recv_timeout(Duration::from_millis(500))
                        .expect("owner must pump the display message before obtaining the WM lock");
                } else { fg.store(88, Ordering::SeqCst); }
            });
            ready.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        choose(&wm, numbered, clicked);
        drain(&wm).unwrap();
    });
    (wm.0.lock().unwrap().monitors[0].selected, fg(), ATTEMPTS.take(), RESTORES.take())
}
#[test]
fn delayed_legacy_consumer_does_not_switch_after_external_focus() {
    let (slot, fg, _, restores) = scenario(false, None, true, false);
    assert_eq!((slot, fg, restores), (0, 88, vec![]));
}
#[test]
fn delayed_numbered_consumer_does_not_switch_after_external_focus() {
    let (slot, fg, _, restores) = scenario(true, None, true, false);
    assert_eq!((slot, fg, restores), (0, 88, vec![]));
}
#[test]
fn recycled_thumbnail_on_same_workspace_cannot_select_replacement() {
    REPLACE_ON_CLICK.set(true);
    for numbered in [false, true] {
        assert_eq!(scenario(numbered, Some(22), false, false), (0, 11, vec![11], vec![]));
    }
}
#[cfg(direct_layout)]
#[test]
fn only_completed_overview_placement_retires_pending_receipt() {
    let mut ws = Workspace::tiles(&[22]);
    DEFER_LAYOUT.set(true);
    ws.update_after_overview_selection().unwrap(); // no receipt is owed
    ws.placement_identity.set(Some(73));
    let result = ws.update_after_overview_selection();
    assert_eq!(ws.placement_identity.get(), Some(73));
    assert!(result.is_err());
    DEFER_LAYOUT.set(false);
    ws.maximized_window = Some(Window { hwnd: 22 });
    ws.update_after_overview_selection().unwrap();
    assert_eq!(ws.placement_identity.get(), Some(73));
    assert_eq!(LAYOUTS.get(), 0);
    ws.maximized_window = None;
    ws.update_after_overview_selection().unwrap();
    assert_eq!(ws.placement_identity.get(), None);
    assert_eq!(LAYOUTS.get(), 1);
}
#[test]
fn explicit_thumbnail_is_the_only_activation_not_workspace_default() {
    for numbered in [true, false] {
        assert_eq!(scenario(numbered, Some(22), false, false), (1, 22, vec![22], vec![21, 22]));
        assert_eq!(CENTERED.get(), 0);
        assert_parked(&[11,12]);
    }
}
#[test]
fn selection_preserves_app_switch_during_visibility_restore() {
    for numbered in [true, false] {
        for external in [88, 21] {
            EXTERNAL.set(external);
            assert_eq!(
                scenario(numbered, Some(22), false, true),
                (1, external, vec![], vec![21, 22])
            );
        }
    }
}
#[test]
fn maximized_target_does_not_activate_via_layout_after_external_switch() {
    MAXIMIZED.set(true);
    for numbered in [true, false] {
        let (slot, fg, attempts, _) = scenario(numbered, None, false, true);
        assert_eq!((slot, fg, attempts), (1, 88, vec![]));
    }
}
#[test]
fn outgoing_foreground_survives_restore_of_higher_workspace() { outgoing_wins(false); }
#[test]
fn outgoing_foreground_survives_restore_of_lower_workspace() { outgoing_wins(true); }
fn outgoing_wins(reverse: bool) {
    EXTERNAL.set(11);
    REVERSE.set(reverse);
    for numbered in [false, true] {
        let (slot, foreground, attempts, _) = scenario(numbered, Some(22), false, true);
        assert_eq!(foreground, 11);
        assert!(attempts.is_empty());
        assert_eq!(POSITIONS.with_borrow(|p| p[&11]), origin(11), "foreground app parked");
        assert_parked(&[21,22]);
        assert_eq!(slot, usize::from(reverse));
        assert_eq!(SHOWN.get(), (1,slot));
        assert_eq!(SLIDES.get(), 0);
    }
}
#[test]
fn lifecycle_message_queued_while_waiting_for_wm_refuses_route() {
    CANCEL_AT_LOCK.set(true);
    assert_eq!(scenario(true, Some(22), true, false), (0, 11, vec![11], vec![]));
    assert_parked(&[21,22]);
}
#[test]
fn both_lifecycle_messages_after_click_refuse_the_actual_selection_consumer() {
    for msg in [WM_CLOSE, WM_DISPLAYCHANGE] {
        ZOOM_MESSAGE.set(msg);
        assert_eq!(scenario(false, Some(22), false, false), (0, 11, vec![11], vec![]));
        assert_parked(&[21,22]);
        assert!(PUBLISHED.take().is_empty());
        assert_eq!(WALLPAPER.get(), 0);
    }
}
#[test]
fn refused_workspace_never_publishes_or_selects_its_monitor() {
    START_MONITOR.set(1);
    REFUSE_SLOT.set(true);
    let (slot,foreground,attempts,_) = scenario(true, Some(22), false, false);
    assert_eq!((slot,foreground,attempts),(0,41,vec![41]));
    assert_eq!(WM.with_borrow(|wm| wm.as_ref().unwrap().lock().focused_monitor), 1);
    assert!(PUBLISHED.take().is_empty());
    assert_eq!(WALLPAPER.get(), 0);
    assert_parked(&[21,22]);
}
#[test]
fn other_monitor_winner_keeps_both_rings_unlike_an_accepted_click() {
    START_MONITOR.set(1);
    EXTERNAL.set(41);
    let (slot, foreground, attempts, _) = scenario(true, Some(22), false, true);
    assert_eq!((slot,foreground,attempts), (0,41,vec![]));
    assert_eq!(WM.with_borrow(|wm| wm.as_ref().unwrap().lock().focused_monitor), 1);
    assert!(PUBLISHED.take().is_empty());
    assert_eq!(WALLPAPER.get(), 0);
    assert_parked(&[21,22]);
    assert_eq!(scenario(true, Some(22), false, false).1, 22);
    assert_eq!(PUBLISHED.take(), [(0,1)]);
    assert_eq!(WALLPAPER.get(), 1);
    assert_parked(&[11,12]);
}
#[test]
fn refusal_after_partial_visibility_restores_only_the_previous_presentation() {
    for switch in [-1, 12] {
        AFTER_FIRST_HIDE.set(switch);
        let (slot, foreground, attempts, _) = scenario(true, Some(22), false, false);
        assert_eq!(slot, 0);
        assert_eq!(foreground, if switch == 12 { 12 } else { 11 });
        assert_eq!(attempts, if switch == 12 { vec![] } else { vec![11] });
        assert_parked(&[21,22]);
    }
}
#[test]
fn cancel_during_restore_retires_destination_before_handoff() {
    CANCEL_ON_RESTORE.set(true);
    let (slot, foreground, attempts, _) = scenario(true, Some(22), false, false);
    assert_eq!((slot, foreground, attempts), (0, 11, vec![11]));
    assert_parked(&[21,22]);
}
#[test]
fn overview_zoom_does_not_start_another_workspace_slide() {
    assert_eq!(scenario(false, Some(22), false, false).1, 22);
    assert_eq!(SLIDES.get(), 0);
    assert_eq!(LAYOUTS.get(), 1);
    assert_eq!(SHOWN.get(), (1,1));
}
#[test]
fn late_wallpaper_switch_or_close_cannot_start_layout_or_activation_after_route_commit() {
    for winner in [-1,21] {
        DURING_WALLPAPER.set(winner);
        let (slot, fg, attempts, _) = scenario(false, Some(22), false, false);
        assert_eq!((slot, fg), (1, if winner == 21 { 21 } else { 31 }));
        assert!(attempts.is_empty());
        assert_eq!(LAYOUTS.get(),0);
        assert_eq!(PUBLISHED.take(), [(0,1)]);
        assert_parked(&[11,12]);
    }
}
#[test]
fn keyboard_uses_the_restored_default() {
    for numbered in [true, false] {
        assert_eq!(scenario(numbered, None, false, false), (1, 21, vec![21], vec![21, 22]));
        assert_eq!(CENTERED.get(), 1);
    }
}
#[test]
fn keyboard_does_not_warp_after_external_activation_of_the_default() {
    EXTERNAL.set(21);
    for numbered in [true, false] {
        assert_eq!(scenario(numbered, None, false, true), (1, 21, vec![], vec![21, 22]));
        assert_eq!(CENTERED.get(), 0);
    }
}
#[test]
fn empty_keyboard_target_hands_off_once_to_desktop() {
    EMPTY.set(true);
    for numbered in [true, false] {
        assert_eq!(scenario(numbered, None, false, false), (1, 77, vec![77], vec![]));
    }
}
#[test]
fn retired_clicked_member_does_not_select_the_default_instead() {
    for numbered in [true, false] {
        assert_eq!(scenario(numbered, Some(99), false, false), (0, 11, vec![11], vec![]));
    }
}
