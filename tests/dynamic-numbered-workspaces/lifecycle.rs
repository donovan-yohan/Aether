// Host adapters for the Win32-free parts of the workspace model. The operations,
// retirement predicates, incarnation resolver and IPC event diff are inserted
// by host.py from production. No HWND visibility or focus operation is mocked as
// a successful test assertion.
use std::collections::{HashMap, VecDeque};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

type Result<T> = color_eyre::Result<T>;
mod eyre { pub type Result<T> = crate::Result<T>; }
trait OptionExt<T> { fn ok_or_eyre(self, message: &'static str) -> Result<T>; }
impl<T> OptionExt<T> for Option<T> {
    fn ok_or_eyre(self, message: &'static str) -> Result<T> { self.ok_or_else(|| message.to_owned()) }
}

#[derive(Clone, Default)]
struct Ring<T> { entries: VecDeque<T>, focused: usize }
impl<T> Ring<T> {
    fn focus(&mut self, focused: usize) { self.focused = focused; }
    fn focused_idx(&self) -> usize { self.focused }
    fn elements(&self) -> &VecDeque<T> { &self.entries }
    fn elements_mut(&mut self) -> &mut VecDeque<T> { &mut self.entries }
}
#[derive(Clone, Default)]
struct Container { windows: Ring<Window>, locked: bool }
impl Container {
    fn focused_window(&self) -> Option<&Window> { self.windows.entries.front() }
    fn windows(&self) -> &VecDeque<Window> { &self.windows.entries }
    fn restore(&mut self) { unreachable!("not a native restoration fixture") }
}
#[derive(Clone, Copy, Default)]
struct Window { hwnd: isize }
impl Window { fn restore(&mut self) { unreachable!("not a native restoration fixture") } }
#[derive(Clone, Default)]
enum WorkspaceLayer { #[default] Tiling, Floating }
#[derive(Clone, Default)]
struct Workspace {
    name: Option<String>, workspace_config: Option<()>, numbered_persistent: bool,
    numbered_overview_identity: WorkspaceRouteIdentity, drag_route_identity: WorkspaceRouteIdentity,
    containers: Ring<Container>, floating_windows: Ring<Window>,
    monocle_container: Option<Container>, maximized_window: Option<Window>,
    monocle_container_restore_idx: Option<usize>, maximized_window_restore_idx: Option<usize>,
    latest_layout: Vec<Rect>, resize_dimensions: Vec<Option<Rect>>, layer: WorkspaceLayer,
    preselected_container_idx: Option<usize>, promotion_swap_container_idx: Option<usize>,
    tile: bool, launcher_owned: bool,
    layout: core::Layout, layout_options: Option<core::LayoutOptions>,
    workspace_padding: Option<i32>, container_padding: Option<i32>,
}
impl Workspace {
    WORKSPACE_METHODS
    // This fixture checks card membership and incarnation, not tile geometry.
    fn project_tiles(&self) -> Vec<Option<Rect>> {
        self.containers().iter().enumerate().map(|(index, _)| self.latest_layout.get(index).copied()).collect()
    }
    fn containers(&self) -> &VecDeque<Container> { &self.containers.entries }
    fn containers_mut(&mut self) -> &mut VecDeque<Container> { &mut self.containers.entries }
    fn floating_windows(&self) -> &VecDeque<Window> { &self.floating_windows.entries }
    fn floating_windows_mut(&mut self) -> &mut VecDeque<Window> { &mut self.floating_windows.entries }
    fn remove_focused_container(&mut self) -> Option<Container> { self.containers.entries.pop_front() }
    fn add_container_to_back(&mut self, container: Container) { self.containers.entries.push_back(container); }
    fn focused_container(&self) -> Option<&Container> { self.containers.entries.front() }
    fn reintegrate_monocle_container(&mut self) -> Result<()> { unreachable!() }
    fn cancel_preselect(&mut self) {
        if let Some(slot) = self.preselected_container_idx.take() { self.containers.entries.remove(slot); }
    }
}
#[derive(Clone, Default)]
struct DesktopReveal(bool);
impl DesktopReveal {
    fn is_active(&self) -> bool { self.0 }
    fn clear(&mut self) { self.0 = false; }
}
#[derive(Clone, Default)]
struct Monitor {
    id: isize, workspaces: Ring<Workspace>, desktop_reveal: DesktopReveal,
    work_area_size: Rect, size: Rect,
    last_focused_workspace: Option<usize>, workspace_names: HashMap<usize, String>,
}
struct OperationDirection;
impl Monitor {
    MONITOR_METHODS
    fn update_workspace_globals(&mut self, _: usize, _: Option<Rect>) {}
    fn workspaces(&self) -> &VecDeque<Workspace> { &self.workspaces.entries }
    fn workspaces_mut(&mut self) -> &mut VecDeque<Workspace> { &mut self.workspaces.entries }
    fn focused_workspace_idx(&self) -> usize { self.workspaces.focused }
    fn focused_workspace_mut(&mut self) -> Option<&mut Workspace> { self.workspaces.entries.get_mut(self.workspaces.focused) }
    fn add_container_with_direction(&mut self, _: Container, _: Option<usize>, _: OperationDirection) -> Result<()> { unreachable!() }
}
#[derive(Clone, Copy, Debug, Default)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
struct WindowManager { monitors: Ring<Monitor>, is_paused: bool, work_area_offset: Option<Rect> }
impl WindowManager { fn monitors(&self) -> &VecDeque<Monitor> { &self.monitors.entries } }
impl WindowManager {
    TIDY_METHOD
    fn monitors_mut(&mut self) -> &mut VecDeque<Monitor> { &mut self.monitors.entries }
}
static DYNAMIC_WORKSPACES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
mod desktop_reveal { pub fn note_app_input() {} pub fn route_changed() {} }
mod animation {
    pub static FORCE_SPLIT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    pub static TOGGLE_LIVE_RESIZE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    pub mod workspace { pub fn is_switching_workspace(id: isize) -> bool { id == 71 } }
}
mod hypr {
    pub(crate) use crate::{check_numbered_workspace_slot, numbered_workspaces};
    pub mod ipc {
        pub(crate) use crate::{IDS_PER_MONITOR, ipc_model::{workspace_id, workspace_of}};
        pub fn on_state(_: &crate::state::State) { crate::PUBLICATIONS.fetch_add(1, crate::Ordering::SeqCst); }
    }
    pub mod rules { pub fn has_workspace_rule(id: i64) -> bool { id == 7 } }
    pub mod special { pub fn overlays_monitor(_: usize, id: isize) -> bool { id == 72 } }
    pub mod launch_workspace {
        pub fn navigation_changed() {}
        pub fn reserves_for_launcher(ws: &crate::Workspace) -> bool { ws.launcher_owned }
        pub fn owns_numbered_workspace(ws: &crate::Workspace) -> bool { ws.launcher_owned }
    }
}
struct WindowsApi;
impl WindowsApi {
    fn foreground_window() -> Result<isize> { unreachable!("fixture uses an exact selected HWND") }
    fn window_thread_process_id(_: isize) -> (u32, u32) { (1, 2) }
}
fn frame(_: isize) -> Option<Rect> { None }
fn parked_rect(_: isize) -> Option<Rect> { None }

OVERVIEW_METHODS
OVERVIEW_FALLBACK

fn fixture() -> WindowManager {
    let mut wm = WindowManager { monitors: Ring::default(), is_paused: false, work_area_offset: None };
    for id in [11, 22] {
        let mut monitor = Monitor { id, ..Default::default() };
        monitor.ensure_workspace_count(1);
        wm.monitors.entries.push_back(monitor);
    }
    wm
}

fn focus(wm: &mut WindowManager, key: u32) -> Result<()> {
    let bind = matching(Trigger::Key(key), ALT, false).pop().ok_or("unbound")?;
    assert_eq!(bind.dispatcher, "workspace");
    let Some(SocketMessage::FocusWorkspaceNumber(slot)) = workspace_messages(&bind.arg, WorkspaceMode::Focus).and_then(|mut m| m.pop()) else { panic!("expected absolute focus") };
    let m = wm.monitors.focused_idx();
    wm.monitors.entries[m].focus_workspace(slot)?;
    wm.tidy_dynamic_workspaces();
    Ok(())
}

mod ipc_model {
    IPC_TYPES
    impl Model { IPC_MEMBERSHIP }
    IPC_EVENTS

    pub(crate) fn project(wm: &crate::WindowManager) -> Model {
        let monitors = wm.monitors().iter().enumerate().map(|(m, monitor)| Monitor {
            name: monitor.id.to_string(), description: String::new(), x: 0, y: 0, width: 0, height: 0, reserved: [0; 4],
            focused_workspace: monitor.focused_workspace_idx(),
            workspace_names: monitor.workspaces().iter().map(|w| w.name.clone()).collect(),
            numbered_slots: Some((0..monitor.workspaces().len()).filter(|&slot| monitor.shows_numbered_workspace(m, slot)).collect()),
        }).collect();
        Model { monitors, focused_monitor: wm.monitors.focused_idx(), ..Default::default() }
    }
}

#[test]
fn alt_pick_omits_holes_and_uses_an_exact_monitor_and_workspace_incarnation() {
    NUMBERED.set(true);
    set_binds(&[], true);
    let mut wm = fixture();
    wm.monitors.focus(1);
    let initial = ipc_model::project(&wm);
    focus(&mut wm, 0x39).unwrap();
    wm.monitors_mut()[1].workspaces_mut()[8].tile = true;
    let views = snapshot(&mut wm);
    assert_eq!(views[1].workspaces.len(), 1);
    assert_eq!(views[1].focused_workspace, 0); // card position is not workspace number
    let route = views[1].workspaces[0].numbered_selection.unwrap();
    assert_eq!(route.resolve_live(&wm, false), Some((1, 8)));
    assert_eq!(route.resolve(&wm), Some((1, 8)));
    let old = ipc_model::project(&wm);
    assert_eq!(old.live_workspaces(), [(0, 0), (1, 8)]);
    let events = ipc_model::events_between(&initial, &old);
    assert!(events.contains(&"createworkspacev2>>19,19".into()));
    assert!(events.contains(&"destroyworkspacev2>>11,11".into()));
    assert_eq!(events.iter().filter(|line| line.starts_with("createworkspacev2>>")).count(), 1);

    focus(&mut wm, 0x30).unwrap();
    assert_eq!(wm.monitors()[0].workspaces().len(), 1);
    assert_eq!(wm.monitors()[1].workspaces().len(), 10);
    assert_eq!(route.resolve_live(&wm, false), None);
    let events = ipc_model::events_between(&old, &ipc_model::project(&wm));
    assert!(events.contains(&"destroyworkspacev2>>19,19".into()));
    assert!(events.contains(&"createworkspacev2>>20,20".into()));
    focus(&mut wm, 0x39).unwrap();
    let new_views = snapshot(&mut wm);
    let new_route = new_views[1].workspaces[0].numbered_selection.unwrap();
    assert_ne!(route, new_route);
    assert_eq!(route.resolve_live(&wm, false), None);
    assert_eq!(route.resolve(&wm), None);
    assert_eq!(new_route.resolve_live(&wm, false), Some((1, 8)));
}

#[test]
fn move_and_last_close_retire_only_empty_inactive_slots() {
    NUMBERED.set(true);
    set_binds(&[], true);
    let mut wm = fixture();
    wm.monitors.focus(1);
    focus(&mut wm, 0x39).unwrap();
    wm.monitors_mut()[1].workspaces_mut()[8].floating_windows_mut().push_back(Window { hwnd: 81 });
    wm.monitors_mut()[1].move_container_to_workspace_from(2, false, None, Some(81)).unwrap();
    assert_eq!(wm.monitors()[1].workspaces()[2].floating_windows()[0].hwnd, 81);
    focus(&mut wm, 0x30).unwrap();
    let occupied = ipc_model::project(&wm);
    assert_eq!(occupied.live_workspaces(), [(0, 0), (1, 2), (1, 9)]);
    // Observe last floating HWND removed; native Destroy delivery is not exercised here.
    wm.monitors_mut()[1].workspaces_mut()[2].floating_windows_mut().pop_back().unwrap();
    wm.tidy_dynamic_workspaces();
    let closed = ipc_model::project(&wm);
    assert_eq!(closed.live_workspaces(), [(0, 0), (1, 9)]);
    assert_eq!(ipc_model::events_between(&occupied, &closed), ["destroyworkspace>>13", "destroyworkspacev2>>13,13"]);
    assert_eq!(wm.monitors()[1].focused_workspace_idx(), 9);
    assert!(wm.monitors_mut()[1].focus_workspace(usize::MAX).is_err());
    assert!(wm.monitors_mut()[1].move_container_to_workspace_from(10, false, None, Some(81)).is_err());
    assert_eq!(wm.monitors()[1].workspaces().len(), 10);
}

#[test]
fn retention_distinguishes_configured_occupied_and_native_owned_slots() {
    NUMBERED.set(true);
    let mut wm = fixture();
    let mon = &mut wm.monitors_mut()[0];
    mon.focus_workspace(9).unwrap();
    let ws = mon.workspaces_mut();
    let mut tile = Container::default();
    tile.windows.entries.push_back(Window { hwnd: 2 });
    ws[0].containers_mut().push_back(tile.clone());
    ws[1].monocle_container = Some(tile);
    ws[2].maximized_window = Some(Window { hwnd: 1 });
    ws[3].name = Some("named".into());
    ws[4].workspace_config = Some(());
    ws[5].numbered_persistent = true;
    ws[7].launcher_owned = true;
    ws[7].latest_layout.push(Rect::default());
    ws[8].latest_layout.push(Rect::default());
    ws[8].containers_mut().push_back(Container::default());
    ws[8].preselected_container_idx = Some(0);
    mon.desktop_reveal.0 = true;
    mon.settle_numbered_workspaces(0);
    assert_eq!(mon.workspaces()[8].latest_layout.len(), 1);
    mon.desktop_reveal.0 = false;
    for role in [71, 72] {
        mon.id = role;
        mon.settle_numbered_workspaces(0);
        assert_eq!(mon.workspaces()[8].latest_layout.len(), 1);
    }
    mon.id = 11;
    mon.settle_numbered_workspaces(0);
    assert!(mon.workspaces()[8].latest_layout.is_empty());
    assert!(mon.workspaces()[8].containers().is_empty());
    assert_eq!(mon.workspaces()[7].latest_layout.len(), 1);
    assert_eq!(snapshot(&mut wm)[0].workspaces.len(), 8); // 3 window roles, 4 retained, 1 focused
}

#[test]
fn off_mode_preserves_dense_overview_and_optional_niri_tail_cleanup() {
    NUMBERED.set(false);
    let mut wm = fixture();
    wm.monitors_mut()[0].focus_workspace(8).unwrap();
    wm.monitors_mut()[0].focus_workspace(0).unwrap();
    wm.tidy_dynamic_workspaces();
    assert_eq!(snapshot(&mut wm)[0].workspaces.len(), 9);
    DYNAMIC_WORKSPACES.store(true, Ordering::SeqCst);
    wm.tidy_dynamic_workspaces();
    DYNAMIC_WORKSPACES.store(false, Ordering::SeqCst);
    assert_eq!(snapshot(&mut wm)[0].workspaces.len(), 1);
}
