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
    #[derive(Default)]
    pub enum WorkspaceLayer {
        #[default]
        Tiling,
        Floating,
    }
}
impl Window {
    fn launcher_owns_hidden_window(self, owner: (u32, u32)) -> bool {
        !case().contains("unownedhide") && owner == WindowsApi::window_thread_process_id(self.hwnd)
    }
    fn restore_for_workspace_owner(self, owner: (u32, u32)) {
        assert_eq!(owner, WindowsApi::window_thread_process_id(self.hwnd));
    }
    fn move_to_area(&mut self, from: &usize, to: &usize) -> Result<(), ()> {
        assert_eq!(PHYSICAL.load(SeqCst), *from as isize);
        PHYSICAL.store(*to as isize, SeqCst);
        Ok(())
    }
    fn visible_workspace_owner(self) -> Option<(u32, u32)> {
        Some(WindowsApi::window_thread_process_id(self.hwnd))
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
static INPUT: AtomicU64 = AtomicU64::new(41);
fn exact_window_monitor(h: isize) -> isize {
    if h == 11 { PHYSICAL.load(SeqCst) } else { 2 }
}
fn publish_launcher_membership(_: &WindowManager) {}
struct WindowsApi;
impl WindowsApi {
    fn launcher_input_tick() -> Option<u32> {
        Some(INPUT.load(SeqCst) as u32)
    }
    fn window_thread_process_id(h: isize) -> (u32, u32) {
        (if h == 12 { 11 } else { h as u32 }, 1)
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
        Some(self.tiles.remove(i))
    }
    fn insert_container_at_idx(&mut self, i: usize, c: Container) {
        self.tiles.insert(i, c);
        self.focus = i;
    }
    fn update_overview_tiles(&mut self) -> Result<(), ()> {
        if self.container_idx_for_window(11).is_some() {
            if case().contains("unsettled") {
                return Ok(());
            }
            if case().contains("deferred") {
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(45));
                    if case().contains("newinput") {
                        INPUT.fetch_add(1, SeqCst);
                    }
                    PHYSICAL.store(2, SeqCst);
                });
            } else {
                PHYSICAL.store(2, SeqCst);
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
    work_area_size: usize,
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
unsafe fn WaitForSingleObject(_: u32, _: u32) -> u32 {
    WAIT_TIMEOUT
}
unsafe fn GetProcessId(h: u32) -> u32 {
    h
}
fn pid_of(h: HWND) -> u32 {
    h.0 as u32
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
        std::thread::spawn(|| {
            let mut w = WM.get().unwrap().lock();
            assert!(!host::owns(&w, 11));
            let route = host::owns(&w, 40);
            let i = if route && !case().contains("rule") {
                w.sel
            } else {
                0
            };
            let slot = w.ms[i].sel;
            w.known_hwnds.insert(40, (i, slot));
            w.ms[i].ws[slot].members.push(Window::from(40));
        });
        true
    }
}
fn placed_window(w: &WindowManager, t: Location, d: &str, p: u32) -> Option<isize> {
    let i = monitor_index(w, t.monitor, d)?;
    let slot = w.ms[i].sel;
    (location(&w.ms[i], slot) == Some(t) && w.known_hwnds.get(&(p as isize)) == Some(&(i, slot)))
        .then_some(p as isize)
}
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
        if c.contains("navigate") {
            EPOCH.fetch_add(1, SeqCst);
        }
        if c.contains("retire") {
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
    pub(super) fn owns(w: &WindowManager, h: isize) -> bool {
        open::owns_placement(w, h)
    }
    pub(super) fn run() {
        let mut ms: Vec<_> = (1..=2)
            .map(|id| Monitor {
                id,
                desktop_reveal: Reveal,
                work_area_size: id as usize,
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
        ms[1].ws[1].tiles.push(group(82));
        let s = receive_line(0, Instant::now());
        if s.is_none() {
            assert!(case().contains("unknown"));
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
        if STARTS.load(SeqCst) > 0 {
            let until = Instant::now() + Duration::from_secs(1);
            while !wm.lock().known_hwnds.contains_key(&40) {
                assert!(Instant::now() < until);
                std::thread::yield_now();
            }
        }
        let w = wm.lock();
        let moved = case().contains("xfer");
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
        assert!(!open::owns_placement(&w, 40));
        eprintln!(
            "starts={} visits={} current={}:{} child={:?} foreground={}",
            STARTS.load(SeqCst),
            VISITS.load(SeqCst),
            w.sel,
            w.ms[1].sel,
            w.known_hwnds.get(&40),
            FG.load(SeqCst)
        );
    }
}
use host::open;
fn main() {
    host::run();
}
