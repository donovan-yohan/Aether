#![allow(dead_code)]
// The WM shape supplies members, focus, and the Win32 boundary. All admission,
// layout mutations, work-area math, and hidden projection come from production.
use color_eyre::eyre::{self, OptionExt};
use core::{Axis, DefaultLayout, Layout, LayoutOptions, Rect, SocketMessage};
use parking_lot::{Mutex, RwLock};
use std::collections::{HashMap, HashSet, VecDeque};
use std::num::{NonZeroU64, NonZeroUsize};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicUsize, Ordering};

#[path = /* ROUTE_PATH */] mod modifier_drag_route;
use modifier_drag_route::{WorkspaceRouteIdentity, unique_monitor_index};
mod workspace { pub(super) use super::Workspace; }
mod core {
    pub use komorebi_layouts::*;
    pub enum SocketMessage { ChangeLayout(DefaultLayout) }
    // The host layouts crate has no Win32 custom variant. Keep that interface
    // uninhabited here; its real variant is type-checked by the Windows gate.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Layout { Default(DefaultLayout), Custom(WindowsCustomLayout) }
    impl Default for Layout { fn default() -> Self { Self::Default(DefaultLayout::BSP) } }
    impl Layout {
        pub fn as_boxed_arrangement(&self) -> Box<dyn Arrangement> {
            match self { Self::Default(layout) => Box::new(*layout), Self::Custom(custom) => match *custom {} }
        }
    }
    #[derive(Clone, Debug, PartialEq)] pub enum WindowsCustomLayout {}
    impl WindowsCustomLayout {
        pub fn first_container_idx(&self, _: usize) -> usize { match *self {} }
        pub fn primary_idx(&self) -> Option<usize> { match *self {} }
    }
}
mod dwindle_tree {
/* DWINDLE */
}
mod niri {
    use super::{AtomicBool, Mutex, Ordering, Rect};
    use std::sync::LazyLock;
/* NIRI */
    pub(super) fn arm_center() { CENTER_ONCE.store(true, Ordering::SeqCst); }
    pub(super) fn center_pending() -> bool { CENTER_ONCE.load(Ordering::SeqCst) }
}
mod animation { pub mod workspace { pub fn is_switching_workspace(_: isize) -> bool { false } } }
mod quit { pub(super) fn requested() -> bool { false } }
fn current_virtual_desktop() -> Option<Vec<u8>> { Some(vec![9]) }
mod hypr {
    use super::DefaultLayout;
    pub(crate) mod display_layout { /* DISPLAY_LAYOUT_SOURCE */ }
    pub(super) fn numbered_workspaces() -> bool { super::NUMBERED.load(super::Ordering::SeqCst) }
    pub mod special { pub fn overlays_monitor(_: usize, _: isize) -> bool { false } }
    pub mod launch_workspace { pub fn reserves_for_launcher(_: &crate::Workspace) -> bool { false } }
    pub mod dispatch {
        use crate::core::SocketMessage;
        pub enum Action { Wm(Vec<SocketMessage>), Unsupported(String) }
        pub fn translate(dispatcher: &str, arg: &str) -> Action {
            let arg = arg.trim();
            let wm = |message| Action::Wm(vec![message]);
            match dispatcher.trim() {
/* SETLAYOUT */
                _ => unreachable!("only the setlayout translator belongs to this binding classifier"),
            }
        }
    }
/* LAYOUT_ACTIONS */
}
mod overview { pub(super) use super::{LayoutEdit, queue_layout_edit}; }
mod stackbar_manager { pub(super) fn should_have_stackbar(count: usize) -> bool { count > 1 } }

#[derive(Clone, Debug, Default)]
struct Ring<T> { entries: VecDeque<T>, idx: usize }
impl<T> Ring<T> {
    fn focused_idx(&self) -> usize { self.idx }
    fn elements(&self) -> &VecDeque<T> { &self.entries }
    fn elements_mut(&mut self) -> &mut VecDeque<T> { &mut self.entries }
}
#[derive(Clone, Copy, Debug, Default)]
struct Window { hwnd: isize }
#[derive(Clone, Debug, Default)]
struct Container { id: String, locked: bool, windows: Vec<Window>, column_width: Option<f32> }
impl Container {
    fn add_window(&mut self, window: Window) { self.id = format!("fixture-{}", window.hwnd); self.windows.push(window); }
    fn windows(&self) -> &[Window] { &self.windows }
    fn focused_window(&self) -> Option<&Window> { self.windows.first() }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct WorkspaceGlobals {
    work_area: Rect, work_area_offset: Option<Rect>,
    window_based_work_area_offset: Option<Rect>, window_based_work_area_offset_limit: isize,
    container_padding: Option<i32>, workspace_padding: Option<i32>, border_offset: i32, border_width: i32,
}
#[derive(Clone, Debug, Default)]
struct CachedLayoutDefault { layout_options: Option<LayoutOptions>, layout_options_rules: Vec<(usize, LayoutOptions)> }
#[derive(Clone, Debug, Default)]
struct Workspace {
    layout: Layout, layout_rules: Vec<(usize, Layout)>, layout_options: Option<LayoutOptions>,
    layout_source: hypr::display_layout::WorkspaceLayoutSource,
    layout_base: Option<Layout>,
    preserve_layout_base: bool,
    display_scrolling_columns: Option<usize>,
    scrolling_columns_override: Option<NonZeroUsize>,
    layout_options_rules: Vec<(usize, LayoutOptions)>, layout_defaults_cache: HashMap<DefaultLayout, CachedLayoutDefault>,
    globals: WorkspaceGlobals, latest_layout: Vec<Rect>, resize_dimensions: Vec<Option<Rect>>, layout_flip: Option<Axis>,
    container_padding: Option<i32>, workspace_padding: Option<i32>, work_area_offset: Option<Rect>,
    work_area_offset_rules: Vec<(usize, Rect)>, apply_window_based_work_area_offset: bool,
    containers: Ring<Container>, floating_windows: Ring<Window>, tile: bool,
    monocle_container: Option<Container>, maximized_window: Option<Window>,
    preselected_container_idx: Option<usize>, promotion_swap_container_idx: Option<usize>,
    drag_route_identity: WorkspaceRouteIdentity, numbered_overview_identity: WorkspaceRouteIdentity,
}
impl Workspace {
/* LAUNCHER_PROJECTION */
    // This case appends to unlocked containers. Lock-aware insertion is a WM boundary.
    fn insert_container_at_idx(&mut self, i:usize, c:Container)->usize {
        assert!(self.containers.entries.iter().all(|c| !c.locked));
        self.containers.entries.insert(i,c); self.resize_dimensions.insert(i,None); self.focus_container(i); i
    }
/* SET_EXPLICIT_LAYOUT */
/* SET_LAYOUT_BASE */
    fn containers(&self) -> &VecDeque<Container> { self.containers.elements() }
    fn add_container_to_back(&mut self, container: Container) { self.containers.entries.push_back(container); }
    fn focus_container(&mut self, idx: usize) { self.containers.idx = idx; }
    fn focused_container_idx(&self) -> usize { self.containers.idx }
    fn focused_container(&self) -> Option<&Container> { self.containers.entries.get(self.containers.idx) }
    fn swap_containers(&mut self, first: usize, second: usize) { self.containers.entries.swap(first, second); self.focus_container(second); }
    fn update_overview_tiles(&mut self) -> eyre::Result<Vec<Option<Rect>>> {
        ACTUAL_PLACEMENTS.fetch_add(1, Ordering::SeqCst);
        Ok(self.project_tiles())
    }
/* LAYOUTS */
}
/* THRESHOLD */
#[derive(Debug, Default)]
struct Reveal(bool);
impl Reveal { fn is_active(&self) -> bool { self.0 } }
#[derive(Debug, Default)]
struct Monitor { id: isize, size: Rect, work_area_size: Rect, workspaces: Ring<Workspace>, desktop_reveal: Reveal }
impl Monitor {
    fn workspaces(&self) -> &VecDeque<Workspace> { self.workspaces.elements() }
    fn workspaces_mut(&mut self) -> &mut VecDeque<Workspace> { self.workspaces.elements_mut() }
    fn focused_workspace_idx(&self) -> usize { self.workspaces.focused_idx() }
    fn shows_numbered_workspace(&self, _: usize, slot: usize) -> bool { slot == self.focused_workspace_idx() || !self.workspaces()[slot].containers().is_empty() }
    fn update_workspace_globals(&mut self, slot: usize, offset: Option<Rect>) {
        let area = self.work_area_size;
        self.workspaces_mut()[slot].globals = WorkspaceGlobals { work_area: area, work_area_offset: offset, border_width: 2, ..Default::default() };
    }
}
#[derive(Debug, Default)]
struct WindowManager { is_paused: bool, monitors: Ring<Monitor>, work_area_offset: Option<Rect>, virtual_desktop_id: Option<Vec<u8>> }
impl WindowManager {
    fn monitors(&self) -> &VecDeque<Monitor> { self.monitors.elements() }
    fn monitors_mut(&mut self) -> &mut VecDeque<Monitor> { self.monitors.elements_mut() }
/* ASSIGN */
}
#[derive(Clone, Copy, Debug)]
struct RECT { left: i32, top: i32, right: i32, bottom: i32 }
#[derive(Clone, Copy)]
struct POINT { x: i32, y: i32 }
static CURSOR: Mutex<Option<POINT>> = Mutex::new(None);
static FOREGROUND: Mutex<isize> = Mutex::new(0);
static ACTUAL_PLACEMENTS: AtomicUsize = AtomicUsize::new(0);
static NUMBERED: AtomicBool = AtomicBool::new(false);
static STACKBAR_TAB_HEIGHT: AtomicI32 = AtomicI32::new(17);
struct WindowsApi;
impl WindowsApi {
    fn cursor_pos() -> eyre::Result<POINT> { (*CURSOR.lock()).ok_or_eyre("cursor unavailable") }
    fn foreground_window() -> eyre::Result<isize> { Ok(*FOREGROUND.lock()) }
    fn window_thread_process_id(h: isize) -> (u32, u32) { (11, h as u32) }
    fn is_window_visible(_: isize) -> bool { false }
}
impl WindowManager { fn desktop_foreground_app(_: isize) -> bool { false } }
mod desktop_reveal {
    pub fn observes_app_input() -> bool { false }
    pub fn note_app_input() { unreachable!() }
}
fn frame(_: isize) -> Option<Rect> { None }
fn parked_rect(hwnd: isize) -> Option<Rect> {
    (hwnd == 73).then_some(Rect { right: 80, bottom: 60, ..Default::default() })
}
enum Input { Edit(Arc<Mutex<WindowManager>>, EditTarget, LayoutEdit) }
static INPUT: Mutex<Vec<Input>> = Mutex::new(Vec::new());
static CAPTURED: Mutex<Option<()>> = Mutex::new(None);
static RELEASE_WM: OnceLock<Arc<Mutex<WindowManager>>> = OnceLock::new();
static DESKTOP_QUEUE: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
#[derive(Clone, Default)]
struct Bind { dispatcher: String, arg: String, submap: Option<String>, flags: Flags }
#[derive(Clone, Default)]
struct Flags { release: bool, non_consuming: bool, repeat: bool, ignore_mods: bool }
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trigger { Key(u32), Mouse }
struct Compiled { trigger: Trigger, mods: u8, bind: Bind }
static TABLE: RwLock<Vec<Compiled>> = RwLock::new(Vec::new());
static SUBMAP: RwLock<Option<String>> = RwLock::new(None);
static MODS: AtomicU8 = AtomicU8::new(0);
static OTHER_KEY: AtomicBool = AtomicBool::new(false);
const SUPER: u8 = 1;
const ALT: u8 = 2;
const CTRL: u8 = 4;
const SHIFT: u8 = 8;
const HC_ACTION: u32 = 0;
const MARKER: usize = 99;
const LLKHF_INJECTED: HookFlags = HookFlags(16);
const LLKHF_UP: HookFlags = HookFlags(128);
struct HookFlags(u32);
#[allow(non_snake_case)]
struct KBDLLHOOKSTRUCT { flags: HookFlags, dwExtraInfo: usize, vkCode: u32, time: u32 }
#[repr(transparent)] struct WPARAM(usize);
#[repr(transparent)] struct LPARAM(isize);
#[repr(transparent)] struct LRESULT(isize);
#[allow(non_snake_case)]
unsafe fn CallNextHookEx(_: Option<()>, _: i32, _: WPARAM, _: LPARAM) -> LRESULT { LRESULT(0) }
fn inject_mask() {}
fn queue(bind: &Bind) { DESKTOP_QUEUE.lock().push((bind.dispatcher.clone(), bind.arg.clone())); }
/* OVERVIEW */
/* KEY_ADMISSION */
mod game_mode { pub fn active() -> bool { false } }
mod hook {
    use super::*;
    use std::sync::atomic::AtomicU32;
    #[allow(non_snake_case)]
    mod windows { pub mod Win32 { pub mod UI { pub mod Input { pub mod KeyboardAndMouse {
        pub unsafe fn GetAsyncKeyState(_: i32) -> i16 { 0 } // unmodified Enter
    }}}}}
    /* KEY_HOOK */
    pub(super) fn send(evt: &KBDLLHOOKSTRUCT) -> isize {
        unsafe { keyboard_proc(HC_ACTION as i32, WPARAM(0), LPARAM(evt as *const _ as isize)).0 }
    }
}

mod overview_edit {
    use super::*;
/* NATIVE_PURE_TESTS */

    #[test]
    fn thumbnail_snapshot_captures_tiled_monocle_and_floating_owners() {
        let mut work = Workspace::default();
        let mut tiled = Container::default();
        tiled.add_window(Window { hwnd: 71 });
        work.add_container_to_back(tiled);
        let mut monocle = Container::default();
        monocle.add_window(Window { hwnd: 72 });
        work.monocle_container = Some(monocle);
        work.floating_windows.entries.push_back(Window { hwnd: 73 });
        let view = workspace_view(&work, BOUNDS, false, None, None);
        assert_eq!(view.windows.iter().map(|w| (w.hwnd, w.owner)).collect::<Vec<_>>(),
                   [(71, (11, 71)), (72, (11, 72)), (73, (11, 73))]);
    }

    #[test]
    fn launcher_threshold_projection_uses_resulting_display_axes_without_touching_live_state() {
        let base = Layout::Default(DefaultLayout::Columns);
        let rows = Layout::Default(DefaultLayout::Rows);
        let mut w = Workspace {layout:base.clone(), preserve_layout_base:true,
            layout_source:hypr::display_layout::WorkspaceLayoutSource::DisplayDefault {fallback:base.clone()},
            layout_rules:vec![(2,rows.clone())], ..Default::default()};
        w.globals.work_area = Rect {left:0,top:0,right:800,bottom:600};
        let mut a=Container::default(); a.add_window(Window{hwnd:41});
        let mut b=Container::default(); b.add_window(Window{hwnd:42});
        w.add_container_to_back(a);
        let saved=vec![Some(Rect {right:40,bottom:56,..Default::default()})];
        w.resize_dimensions=saved.clone();
        let before=ACTUAL_PLACEMENTS.load(Ordering::SeqCst);
        let actual=w.project_launcher_tile(&b);
        // Independent explicit Rows control already on the effective axis.
        let mut control=w.clone(); control.layout=rows; control.layout_rules.clear();
        control.insert_container_at_idx(1,b); let expected=control.project_tiles()[1];
        control.resize_dimensions.fill(None);
        assert_ne!(expected,control.project_tiles()[1],"must distinguish losing the previously dormant axis");
        assert_eq!(actual,expected);
        assert_eq!((w.layout,w.resize_dimensions,w.containers.entries.len(),w.containers.idx),(base,saved,1,0));
        assert_eq!(ACTUAL_PLACEMENTS.load(Ordering::SeqCst),before);
    }

    #[test]
    fn scoped_resize_constraints_use_scratch_deltas_without_erasing_saved_axes() {
        let resize = vec![Some(Rect { left: 4, top: 7, right: 11, bottom: 19 }), Some(Rect::default())];
        let mut ws = Workspace {
            layout: Layout::Default(DefaultLayout::Rows),
            layout_source: hypr::display_layout::WorkspaceLayoutSource::DisplayDefault { fallback: Layout::Default(DefaultLayout::BSP) },
            resize_dimensions: resize.clone(),
            ..Default::default()
        };
        let constrained = ws.constrain_arrangement_resize(false).expect("scoped layout uses scratch deltas");
        assert_eq!(constrained[0].unwrap().right, 0);
        assert_eq!(constrained[0].unwrap().bottom, 19);
        assert_eq!(ws.resize_dimensions, resize);
        ws.layout_source = Default::default();
        assert!(ws.constrain_arrangement_resize(false).is_none());
        assert_eq!(ws.resize_dimensions, constrained);
    }

    #[test]
    fn key_to_numbered_card_projects_hidden_tiles_and_fences_stale_and_unsupported_intents() -> eyre::Result<()> {
        NUMBERED.store(true, Ordering::SeqCst);
        let mut wm = WindowManager::default();
        for (index, id) in [17, 18].into_iter().enumerate() {
            let bounds = Rect { left: (index as i32) * 800, ..BOUNDS };
            let mut monitor = Monitor { id, size: bounds, work_area_size: bounds, ..Default::default() };
            for _ in 0..3 {
                monitor.workspaces_mut().push_back(Workspace {
                    tile: true, layout: Layout::Default(DefaultLayout::Columns),
                    workspace_padding: Some(12), container_padding: Some(9), ..Default::default()
                });
            }
            wm.monitors_mut().push_back(monitor);
        }
        let hidden = &mut wm.monitors_mut()[1].workspaces_mut()[2];
        for hwnd in [2001, 2002] {
            let mut container = Container::default();
            container.add_window(Window { hwnd });
            hidden.add_container_to_back(container);
        }
        hidden.focus_container(1);
        let views = snapshot(&mut wm);
        assert_eq!(views[1].workspaces.len(), 2, "dense slot one is not a painted card");
        let keyboard = views[0].workspaces[0].route.unwrap();
        let pointer = views[1].workspaces[1].route.unwrap();
        assert_eq!(views[1].workspaces[1].selection, Some(pointer));
        let before = views[1].workspaces[1].windows.iter().map(|w| w.rect).collect::<Vec<_>>();
        assert_eq!(before.len(), 2);
        assert_ne!(before[0].left, before[1].left);
        *EDIT_SURFACE.lock() = EditSurface { session: 1, ready: true, screens: vec![
            (301, EditScreen { bounds: views[0].size, selected: 0, cards: vec![card(0, Some(keyboard))] }),
            (302, EditScreen { bounds: views[1].size, selected: 0, cards: vec![card(0, None), card(120, Some(pointer))] }),
        ] };
        let state = wm;
        let wm = Arc::clone(RELEASE_WM.get_or_init(|| Arc::new(Mutex::new(WindowManager::default()))));
        *wm.lock() = state;
        let resolved = |dispatcher: &str, arg: &str| Bind { dispatcher: dispatcher.into(), arg: arg.into(), ..Default::default() };
        let rows = resolved("setlayout", "rows");
        *FOREGROUND.lock() = 301;
        *CURSOR.lock() = Some(POINT { x: 1019, y: 90 }); // last pixel on the non-focused monitor's card
        assert!(queue_key(&rows, false, None).is_some()); // no repeat must not navigate instead
        assert!(INPUT.lock().is_empty());
        let cursor = CURSOR.lock().take();
        assert!(queue_key(&rows, true, None).is_some(), "missing native cursor does not leak to desktop");
        assert!(INPUT.lock().is_empty());
        *CURSOR.lock() = cursor;
        assert!(queue_key(&rows, true, None).is_some());
        *CURSOR.lock() = Some(POINT { x: 1020, y: 90 }); // moving after admission cannot retarget
        let Input::Edit(owner, target, edit) = INPUT.lock().pop().expect("accepted input");
        assert!(Arc::ptr_eq(&wm, &owner));
        assert_eq!(target.route, pointer);
        let live = |target| EDIT_SURFACE.lock().is_live(target);
        {
            let mut wm = wm.lock();
            wm.virtual_desktop_id = Some(vec![8]);
            assert!(commit_layout_edit(&mut wm, live, target, edit)?.is_none());
            wm.virtual_desktop_id = Some(vec![9]);
            wm.is_paused = true;
            assert!(commit_layout_edit(&mut wm, live, target, edit)?.is_none());
            wm.is_paused = false;
            let hidden = &mut wm.monitors_mut()[1].workspaces_mut()[2];
            hidden.layout_rules.push((2, Layout::Default(DefaultLayout::Columns)));
            assert!(commit_layout_edit(&mut wm, live, target, edit)?.is_none());
            wm.monitors_mut()[1].workspaces_mut()[2].layout_rules.clear();
        }
        let edited = commit_layout_edit(&mut wm.lock(), live, target, edit)?.expect("exact live target");
        assert_eq!(edited.windows.iter().map(|window| window.hwnd).collect::<Vec<_>>(), [2001, 2002]);
        assert_eq!(edited.windows[0].rect.left, edited.windows[1].rect.left);
        assert!(edited.windows[0].rect.top < edited.windows[1].rect.top);
        assert_eq!(ACTUAL_PLACEMENTS.load(Ordering::SeqCst), 0);
        {
            let mut wm = wm.lock();
            let reopened = snapshot(&mut wm);
            assert_eq!(reopened[1].workspaces[1].windows[0].rect, edited.windows[0].rect);
            let hidden = &wm.monitors()[1].workspaces()[2];
            assert_eq!(hidden.layout, Layout::Default(DefaultLayout::Rows));
            assert_eq!(hidden.layout_source, hypr::display_layout::WorkspaceLayoutSource::Explicit);
            assert_eq!(hidden.focused_container_idx(), 1);
            assert!(hidden.latest_layout.is_empty());
            assert_eq!(wm.monitors.focused_idx(), 0);
            assert!(wm.monitors().iter().all(|monitor| monitor.focused_workspace_idx() == 0));
            assert_eq!(wm.monitors()[0].workspaces()[0].layout, Layout::Default(DefaultLayout::Columns));
        }
        assert!(queue_key(&resolved("layoutmsg", "swapwithmaster"), true, None).is_some());
        assert!(queue_key(&resolved("layoutmsg", "mfact exact 0.7"), true, None).is_some());
        assert!(queue_key(&resolved("resizeactive", "50 0"), true, None).is_some());
        assert!(INPUT.lock().is_empty() && DESKTOP_QUEUE.lock().is_empty());
        *CURSOR.lock() = Some(POINT { x: 800, y: 90 });
        assert!(queue_key(&rows, true, None).is_some(), "blocked hovered card is still owned");
        assert!(INPUT.lock().is_empty() && DESKTOP_QUEUE.lock().is_empty());
        *CURSOR.lock() = Some(POINT { x: 920, y: 90 });
        assert!(queue_key(&resolved("setlayout", "grid"), true, None).is_some());
        let Input::Edit(_, stale, grid) = INPUT.lock().pop().unwrap();
        EDIT_SURFACE.lock().session += 1;
        assert!(commit_layout_edit(&mut wm.lock(), live, stale, grid)?.is_none());
        assert!(queue_key(&resolved("setlayout", "grid"), true, None).is_some());
        let Input::Edit(_, stale, grid) = INPUT.lock().pop().unwrap();
        let mut held = wm.lock();
        let hidden = &mut held.monitors_mut()[1].workspaces_mut()[2];
        *hidden = hidden.clone(); // same slots, HWNDs and options, but a different incarnation
        assert!(commit_layout_edit(&mut held, live, stale, grid)?.is_none());
        assert_eq!(held.monitors()[1].workspaces()[2].layout, Layout::Default(DefaultLayout::Rows));
        assert_eq!(held.monitors()[0].workspaces()[0].layout, Layout::Default(DefaultLayout::Columns));
        drop(held);
        *FOREGROUND.lock() = 700;
        assert!(queue_key(&rows, true, None).is_none());
        assert_eq!(*DESKTOP_QUEUE.lock(), [("setlayout".into(), "rows".into())]);
        assert!(INPUT.lock().is_empty());
        Ok(())
    }

    #[test]
    fn release_after_close_or_reopen_never_dispatches_an_old_overview_press() {
        let _wm = RELEASE_WM.get_or_init(|| Arc::new(Mutex::new(WindowManager::default())));
        const ENTER: u32 = 0x0d;
        fn key(vk: u32, up: bool, injected: bool) -> isize {
            let flags = if up { LLKHF_UP.0 } else { 0 } | if injected { LLKHF_INJECTED.0 } else { 0 };
            hook::send(&KBDLLHOOKSTRUCT { flags: HookFlags(flags), dwExtraInfo: 0, vkCode: vk, time: 100 })
        }
        let route = WorkspaceRoute { monitor: 17, identity: NonZeroU64::new(1).unwrap() };
        let open = |session| {
            *FOREGROUND.lock() = 301;
            *EDIT_SURFACE.lock() = EditSurface { session, ready: true, screens: vec![(301,
                EditScreen { bounds: BOUNDS, selected: 0, cards: vec![card(0, Some(route))] })] };
        };
        let close = || {
            EDIT_SURFACE.lock().ready = false;
            EDIT_SURFACE.lock().screens.clear();
            *FOREGROUND.lock() = 900;
        };
        INPUT.lock().clear();
        DESKTOP_QUEUE.lock().clear();
        *CURSOR.lock() = Some(POINT { x: 10, y: 10 });
        TABLE.write().push(Compiled { trigger: Trigger::Key(ENTER), mods: 0, bind: Bind {
            dispatcher: "setlayout".into(), arg: "rows".into(),
            flags: Flags { release: true, ..Default::default() }, ..Default::default()
        } });
        close();
        assert_eq!(key(ENTER, false, false), 0);
        assert_eq!(key(ENTER, true, false), 1);
        assert_eq!(DESKTOP_QUEUE.lock().pop(), Some(("setlayout".into(), "rows".into())));
        open(10);
        assert_eq!(key(ENTER, false, false), 1);
        assert!(INPUT.lock().is_empty());
        assert_eq!(key(ENTER, true, false), 1);
        assert!(matches!(INPUT.lock().pop(), Some(Input::Edit(_, target, LayoutEdit::Select(DefaultLayout::Rows))) if target.route == route && target.session == 10));
        assert!(DESKTOP_QUEUE.lock().is_empty());
        assert_eq!(key(ENTER, false, false), 1);
        close();
        assert_eq!(key(ENTER, true, false), 1);
        assert!(DESKTOP_QUEUE.lock().is_empty(), "the retired overview press reached desktop dispatch");
        open(11);
        assert_eq!(key(ENTER, false, false), 1);
        close();
        open(12); // Deliberately reuse the overlay HWND as well as the workspace route.
        assert_eq!(key(ENTER, true, false), 1);
        assert!(INPUT.lock().is_empty() && DESKTOP_QUEUE.lock().is_empty());
        assert_eq!(key(ENTER, false, false), 1);
        assert_eq!(key(ENTER, true, false), 1);
        assert!(matches!(INPUT.lock().pop(), Some(Input::Edit(_, target, _)) if target.session == 12));
        // Repeated key-down must not apply on the successor even for a repeat bind.
        TABLE.write()[0].bind.flags = Flags { repeat: true, ..Default::default() };
        assert_eq!(key(ENTER, false, false), 1);
        assert!(matches!(INPUT.lock().pop(), Some(Input::Edit(_, target, _)) if target.session == 12));
        close();
        open(13);
        assert_eq!(key(ENTER, false, false), 1);
        assert_eq!(key(ENTER, true, false), 1);
        assert!(INPUT.lock().is_empty() && DESKTOP_QUEUE.lock().is_empty());

        // A lone modifier release uses the same fence without swallowing the modifier event.
        const LEFT_ALT: u32 = 0xa4;
        TABLE.write()[0].trigger = Trigger::Key(LEFT_ALT);
        TABLE.write()[0].bind.flags = Flags { release: true, ..Default::default() };
        assert_eq!(key(LEFT_ALT, false, false), 0);
        assert_eq!(key(LEFT_ALT, true, false), 0);
        assert!(matches!(INPUT.lock().pop(), Some(Input::Edit(_, target, _)) if target.session == 13));
        assert_eq!(key(LEFT_ALT, false, false), 0);
        close();
        assert_eq!(key(LEFT_ALT, true, false), 0);
        assert!(INPUT.lock().is_empty() && DESKTOP_QUEUE.lock().is_empty());
        TABLE.write().clear();
    }

    #[test]
    fn hidden_scrolling_preview_leaves_real_center_request_and_split_rules_untouched() {
        let mut workspace = Workspace { layout: Layout::Default(DefaultLayout::Scrolling), ..Default::default() };
        workspace.globals.work_area = BOUNDS;
        for hwnd in [3001, 3002, 3003] {
            let mut container = Container::default();
            container.add_window(Window { hwnd });
            workspace.add_container_to_back(container);
        }
        niri::arm_center();
        assert_eq!(workspace.project_tiles().iter().flatten().count(), 2);
        assert!(niri::center_pending());
        let _ = niri::columns(&BOUNDS, &[None; 3], 0, &[], 0);
        assert!(!niri::center_pending());
        workspace.globals.work_area.right = 80;
        assert!(workspace.project_tiles().iter().flatten().all(|rect| rect.right <= 80));
        workspace.globals.work_area = BOUNDS;

        workspace.layout = Layout::Default(DefaultLayout::BSP);
        let options = LayoutOptions {
            scrolling: None, grid: None, column_ratios: None, row_ratios: None, dwindle: Some(Default::default()),
        };
        workspace.layout_defaults_cache.insert(DefaultLayout::BSP, CachedLayoutDefault {
            layout_options: None, layout_options_rules: vec![(2, options)],
        });
        assert!(!LayoutEdit::ToggleSplit.apply(&mut workspace).unwrap());
        assert!(workspace.layout_options.is_none(), "rule refusal must not install an explicit override");
    }

    #[test]
    fn chain_split_and_partial_tree_preserve_unrelated_splits() {
        let mut workspace = Workspace {
            layout: Layout::Default(DefaultLayout::BSP),
            layout_options: Some(LayoutOptions {
                scrolling: None, grid: None, column_ratios: None, row_ratios: None, dwindle: Some(Default::default()),
            }),
            ..Default::default()
        };
        workspace.globals.work_area = BOUNDS;
        for hwnd in [4001, 4002, 4003] {
            let mut container = Container::default();
            container.add_window(Window { hwnd });
            workspace.add_container_to_back(container);
        }
        workspace.focus_container(2);
        let before = workspace.project_tiles();
        assert!(LayoutEdit::ToggleSplit.apply(&mut workspace).unwrap());
        let after = workspace.project_tiles();
        assert_eq!(before[0], after[0]);
        assert_ne!(before[1..], after[1..]);
        assert_eq!(workspace.layout_flip, None);

        let ids: Vec<_> = workspace.containers().iter().map(|c| c.id.clone()).collect();
        dwindle_tree::insert(&ids[..2], &ids, &ids[1], &ids[2], false, false, 0, &[]);
        let tree_before = workspace.project_tiles();
        let mut moved = workspace.clone();
        moved.containers.entries.remove(0);
        moved.focus_container(1);
        assert!(!LayoutEdit::ToggleSplit.apply(&mut moved).unwrap());
        let _ = moved.project_tiles();
        assert_eq!(workspace.project_tiles(), tree_before, "projection cannot claim the peer tree");
    }
}
