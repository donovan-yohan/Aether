// Host adapters for the Win32-free parts of the workspace model. The operations,
// retirement predicates, incarnation resolver and IPC event diff are inserted
// by host.py from production. No HWND visibility or focus operation is mocked as
// a successful test assertion.
use std::collections::{HashMap, VecDeque};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

type Result<T> = color_eyre::Result<T>;
mod eyre { pub type Result<T> = crate::Result<T>; pub(crate) use bail; }
#[cfg(launcher_placement)]
static INITIAL_CONFIGURATION_LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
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
    fn focused_window(&self) -> Option<&Window> { self.windows.entries.get(self.focused_window_idx()) }
    fn windows(&self) -> &VecDeque<Window> { &self.windows.entries }
    fn windows_mut(&mut self) -> &mut VecDeque<Window> { &mut self.windows.entries }
    fn focused_window_idx(&self) -> usize { self.windows.focused }
    fn focus_window(&mut self, slot: usize) { self.windows.focus(slot); }
    fn load_focused_window(&self) { assert!(self.focused_window().is_some()); }
    fn restore(&mut self) { unreachable!("not a native restoration fixture") }
}
const TAB_PROXY: isize = isize::MAX;
const IME: isize = isize::MAX - 1;
const IME_UI: isize = isize::MAX - 2;
#[derive(Clone, Copy, Default)]
struct Window { hwnd: isize }
impl Window {
    // Synthetic handles have no Win32 owner relationship. The owned-tile host tests that boundary.
    fn index_owned_tiles(_: &VecDeque<Monitor>) {}
    fn refresh_owned_tiles(_: &VecDeque<Monitor>, _: bool) {}
    fn restore(&mut self) { unreachable!("not a native restoration fixture") }
    fn exe(&self) -> Result<()> {
        if self.hwnd < 0 { Err("unreadable synthetic HWND".into()) } else { Ok(()) }
    }
    fn class(self) -> Result<String> {
        let class = match self.hwnd {
            TAB_PROXY => "Windows.Internal.Shell.TabProxyWindow",
            IME => "IME",
            IME_UI => "MSCTFIME UI",
            _ => "Chrome_WidgetWin_1",
        };
        Ok(class.into())
    }
    fn is_focused(&self) -> bool { false }
    fn minimize(&self) { unreachable!("fixture has no native foreground window") }
}
#[derive(Clone, Default)]
enum WorkspaceLayer { #[default] Tiling, Floating }
#[derive(Clone, Default)]
struct WorkspaceConfig { workspace_rules: Option<Vec<()>>, initial_workspace_rules: Option<Vec<()>> }
#[derive(Clone, Default)]
struct Workspace {
    name: Option<String>, workspace_config: Option<WorkspaceConfig>, numbered_persistent: bool,
    numbered_overview_identity: WorkspaceRouteIdentity, drag_route_identity: WorkspaceRouteIdentity,
    placement_identity: WorkspaceRouteIdentity,
    containers: Ring<Container>, floating_windows: Ring<Window>,
    monocle_container: Option<Container>, maximized_window: Option<Window>,
    monocle_container_restore_idx: Option<usize>, maximized_window_restore_idx: Option<usize>,
    latest_layout: Vec<Rect>, resize_dimensions: Vec<Option<Rect>>, layer: WorkspaceLayer,
    preselected_container_idx: Option<usize>, promotion_swap_container_idx: Option<usize>,
    tile: bool, launcher_owned: bool,
    layout: core::Layout, layout_options: Option<core::LayoutOptions>, layout_rules: Vec<(usize, core::Layout)>,
    #[cfg(display_layouts)]
    layout_source: display_layout::WorkspaceLayoutSource,
    display_scrolling_columns: Option<usize>,
    layout_base: Option<core::Layout>,
    layout_options_rules: Vec<(usize, core::LayoutOptions)>,
    layout_defaults_cache: HashMap<DefaultLayout, core::LayoutOptions>,
    layout_flip: Option<bool>,
    preserve_layout_base: bool,
    layout_retiles: usize, topology_updates: usize,
    workspace_padding: Option<i32>, container_padding: Option<i32>,
}
impl Workspace {
    WORKSPACE_METHODS
    WORKSPACE_UPDATE_METHODS
    PARTIAL_PLACEMENTS
    // Keep historical --source controls on their original update ABI.
    #[cfg(launcher_placement)]
    fn update_inner(&mut self, animate: bool, projection: Option<&mut Vec<Option<Rect>>>, preserve_resize: bool, launcher: Option<LauncherTile<'_>>) -> Result<bool> {
        INITIAL_CONFIG_CHECK
        if let Some(target) = launcher {
            assert!(!animate && projection.is_none() && !preserve_resize);
            assert_eq!((target.hwnd, target.owner), (17, (19, 23)));
            if !(target.consent)() { return Err("stale launcher owner".into()); }
        } else if projection.is_some() { assert!(!animate && !preserve_resize); }
        else { assert!(animate); }
        self.apply_layout_rules();
        if preserve_resize { self.layout_retiles += 1; fixture_display_placement(self)?; }
        Ok(true)
    }
    #[cfg(not(launcher_placement))]
    fn update_inner(&mut self, _: bool, _: Option<&mut Vec<Option<Rect>>>, preserve_resize: bool) -> Result<()> {
        self.apply_layout_rules();
        if preserve_resize { self.layout_retiles += 1; fixture_display_placement(self)?; }
        Ok(())
    }
    fn focused_container_idx(&self) -> usize { self.containers.focused }
    fn focus_container(&mut self, slot: usize) { self.containers.focus(slot); }
    fn remove_container(&mut self, slot: usize) { self.containers_mut().remove(slot); }
    fn remove_container_by_idx(&mut self, slot: usize) { self.remove_container(slot); }
    // This fixture checks card membership and incarnation, not tile geometry.
    fn project_tiles(&self) -> Vec<Option<Rect>> {
        self.containers().iter().enumerate().map(|(index, _)| self.latest_layout.get(index).copied()).collect()
    }
    fn containers(&self) -> &VecDeque<Container> { &self.containers.entries }
    fn containers_mut(&mut self) -> &mut VecDeque<Container> { &mut self.containers.entries }
    fn floating_windows(&self) -> &VecDeque<Window> { &self.floating_windows.entries }
    fn focused_floating_window_idx(&self) -> usize { self.floating_windows.focused_idx() }
    fn floating_windows_mut(&mut self) -> &mut VecDeque<Window> { &mut self.floating_windows.entries }
    fn remove_focused_container(&mut self) -> Option<Container> { self.containers.entries.pop_front() }
    fn add_container_to_back(&mut self, container: Container) { self.containers.entries.push_back(container); }
    fn focused_container(&self) -> Option<&Container> { self.containers.entries.get(self.focused_container_idx()) }
    fn focused_container_mut(&mut self) -> Option<&mut Container> { self.containers.entries.get_mut(self.containers.focused) }
    fn focused_floating_window(&self) -> Option<&Window> { self.floating_windows().get(self.focused_floating_window_idx()) }
    RESTORE_TRANSITIONS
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
    name: String, device: String, device_id: String, serial_number_id: Option<String>,
    display_layout_default: Option<DefaultLayout>,
    display_scrolling_columns: Option<usize>,
    #[cfg(display_layouts)]
    startup_preference_serial: Option<String>,
    work_area_offset: Option<Rect>, window_based_work_area_offset: Option<Rect>, window_based_work_area_offset_limit: usize,
    work_area_size: Rect, size: Rect,
    last_focused_workspace: Option<usize>, workspace_names: HashMap<usize, String>,
    container_padding: Option<i32>, workspace_padding: Option<i32>, wallpaper: Option<()>, floating_layer_behaviour: (),
}
struct OperationDirection;
impl Monitor {
    MONITOR_METHODS
    fn placeholder() -> Self { Self { name: "PLACEHOLDER".into(), ..Self::default() } }
    fn update_workspace_globals(&mut self, _: usize, _: Option<Rect>) {}
    fn update_workspaces_globals(&mut self, _: Option<Rect>) {}
    fn update_focused_workspace(&mut self, _: Option<Rect>) -> Result<()> {
        #[cfg(display_layouts)]
        PLACE_ATTEMPTS.lock().push(self.id);
        #[cfg(display_layouts)]
        if FAIL_PLACE_ON.compare_exchange(self.id, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            return Err("synthetic native placement failure".into());
        }
        if let Some(workspace) = self.focused_workspace_mut() { workspace.topology_updates += 1; workspace.update()?; }
        Ok(())
    }
    #[cfg(display_layouts)]
    fn load_focused_workspace(&mut self, _: bool) -> Result<()> {
        FOCUS_LOADS.lock().push((self.id, true));
        if FAIL_FOCUS_LOAD_ON.compare_exchange(self.id, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            return Err("synthetic native load failure".into());
        }
        Ok(())
    }
    #[cfg(display_layouts)]
    fn load_focused_workspace_passively(&mut self) -> Result<()> { FOCUS_LOADS.lock().push((self.id, false)); Ok(()) }

    fn workspaces(&self) -> &VecDeque<Workspace> { &self.workspaces.entries }
    fn workspaces_mut(&mut self) -> &mut VecDeque<Workspace> { &mut self.workspaces.entries }
    fn focused_workspace_idx(&self) -> usize { self.workspaces.focused }
    fn focused_workspace_mut(&mut self) -> Option<&mut Workspace> { self.workspaces.entries.get_mut(self.workspaces.focused) }
    fn add_container_with_direction(&mut self, _: Container, _: Option<usize>, _: OperationDirection) -> Result<()> { unreachable!() }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
struct WindowManager {
    monitors: Ring<Monitor>, is_paused: bool, work_area_offset: Option<Rect>,
    #[cfg(display_layouts)]
    display_layout_rules: display_layout::Rules,
    #[cfg(display_layouts)]
    display_layout_inventory: Vec<display_layout::Identity>,
    known_hwnds: HashMap<isize, (usize, usize)>, mouse_follows_focus: bool, monitor_usr_idx_map: HashMap<usize, usize>,
}
impl WindowManager { fn monitors(&self) -> &VecDeque<Monitor> { &self.monitors.entries } }
impl WindowManager {
    TIDY_METHOD
    MONITOR_LOOKUP
    SWAP_METHOD
    RESTORE_METHOD
    SET_WORKSPACE_LAYOUT
    fn monitors_mut(&mut self) -> &mut VecDeque<Monitor> { &mut self.monitors.entries }
    fn focused_monitor_idx(&self) -> usize { self.monitors.focused_idx() }
    fn focused_workspace_idx(&self) -> Result<usize> { self.monitors().get(self.focused_monitor_idx()).map(Monitor::focused_workspace_idx).ok_or_eyre("no monitor") }
    fn focus_monitor(&mut self, idx: usize) -> Result<()> { self.monitors.focus(idx); Ok(()) }
    fn focus_workspace(&mut self, idx: usize) -> Result<()> { let m = self.focused_monitor_idx(); self.monitors_mut()[m].focus_workspace(idx) }
    #[cfg(display_layouts)]
    fn update_focused_workspace(&mut self, _: bool, _: bool) -> Result<()> { self.update_focused_workspace_by_monitor_idx(self.focused_monitor_idx()) }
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
        pub fn broadcast_events(lines: &[String]) { assert_eq!(lines, &["configreloaded>>"]); }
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
    #[cfg(not(display_layouts))]
    fn window_thread_process_id(_: isize) -> (u32, u32) { (1, 2) }
}
fn frame(_: isize) -> Option<Rect> { None }
fn parked_rect(_: isize) -> Option<Rect> { None }

OVERVIEW_METHODS
OVERVIEW_FALLBACK

fn fixture() -> WindowManager {
    let mut wm = WindowManager {
        monitors: Ring::default(), is_paused: false, work_area_offset: None,
        #[cfg(display_layouts)]
        display_layout_rules: Default::default(),
        #[cfg(display_layouts)]
        display_layout_inventory: vec![],
        known_hwnds: HashMap::new(), mouse_follows_focus: false, monitor_usr_idx_map: HashMap::new(),
    };
    for id in [11, 22] {
        let mut monitor = Monitor { id, ..Default::default() };
        monitor.ensure_workspace_count(1);
        wm.monitors.entries.push_back(monitor);
    }
    wm
}

#[cfg(restore_transitions)]
mod saved_tiles {
    use super::*;

    fn restore(work: Workspace) -> Workspace {
        let mut manager = fixture();
        let mut monitors = fixture().monitors;
        let monitor = &mut monitors.elements_mut()[1];
        monitor.ensure_workspace_count(2);
        monitor.workspaces_mut()[1] = work;
        manager.apply_state(State { monitors });
        manager.monitors()[1].workspaces()[1].clone()
    }

    #[test]
    fn restored_input_helpers_do_not_displace_the_app() {
        let mut work = Workspace::default();
        for hwnd in [IME, 10, IME_UI] {
            work.add_container_to_back(cached_members_container(&[hwnd]));
        }
        work.focus_container(2);
        let restored = restore(work);
        assert_eq!(restored.containers().len(), 1);
        assert_eq!(restored.restore_focus_candidate().unwrap().hwnd, 10);
    }

    #[test]
    fn focused_container_survives_a_removed_predecessor() {
        let mut work = Workspace::default();
        for hwnd in [TAB_PROXY, 10, 20] {
            work.add_container_to_back(cached_members_container(&[hwnd]));
        }
        work.focus_container(1);
        let restored = restore(work);
        assert_eq!(restored.containers().len(), 2);
        assert_eq!(restored.restore_focus_candidate().unwrap().hwnd, 10);
        assert_eq!(
            restore(restored).restore_focus_candidate().unwrap().hwnd,
            10
        );
    }

    #[test]
    fn focused_stack_member_survives_a_removed_predecessor() {
        let mut work = Workspace::default();
        let mut stack = cached_members_container(&[TAB_PROXY, 11, 12]);
        stack.focus_window(1);
        work.add_container_to_back(stack);
        assert_eq!(restore(work).restore_focus_candidate().unwrap().hwnd, 11);
    }

    #[test]
    fn floating_focus_survives_a_removed_predecessor() {
        let mut work = Workspace::default();
        work.layer = WorkspaceLayer::Floating;
        work.floating_windows_mut()
            .extend([TAB_PROXY, 21, 22].map(|hwnd| Window { hwnd }));
        work.floating_windows.focus(1);
        assert_eq!(restore(work).restore_focus_candidate().unwrap().hwnd, 21);
    }

    #[test]
    fn pruning_only_tiles_keeps_an_explicitly_selected_floating_layer() {
        for hwnd in [TAB_PROXY, -1] {
            let mut work = Workspace::default();
            work.add_container_to_back(cached_members_container(&[hwnd]));
            work.add_container_to_back(cached_members_container(&[23]));
            work.layer = WorkspaceLayer::Floating;
            let restored = restore(work);
            assert_eq!(restored.containers().len(), 1);
            assert!(restored.floating_windows().is_empty());
            assert!(matches!(restored.layer, WorkspaceLayer::Floating));
        }
    }

    #[test]
    fn a_maximized_float_keeps_its_layer_when_another_float_is_pruned() {
        let mut work = Workspace::default();
        work.layer = WorkspaceLayer::Floating;
        work.floating_windows_mut()
            .push_back(Window { hwnd: TAB_PROXY });
        work.maximized_window = Some(Window { hwnd: 24 });
        work.maximized_window_restore_idx = Some(0);
        let restored = restore(work);
        assert!(restored.floating_windows().is_empty());
        assert_eq!(restored.restore_focus_candidate().unwrap().hwnd, 24);
        assert!(matches!(restored.layer, WorkspaceLayer::Floating));
    }

    #[test]
    fn last_floating_proxy_returns_focus_to_the_tile() {
        let mut work = Workspace::default();
        work.add_container_to_back(cached_members_container(&[23]));
        work.layer = WorkspaceLayer::Floating;
        work.floating_windows_mut()
            .push_back(Window { hwnd: TAB_PROXY });
        let restored = restore(work);
        assert!(restored.floating_windows().is_empty());
        assert_eq!(restored.restore_focus_candidate().unwrap().hwnd, 23);
    }

    #[test]
    fn monocle_preserves_its_focused_member_and_middle_insertion_slot() {
        let mut work = Workspace::default();
        for hwnd in [TAB_PROXY, 10, 20] {
            work.add_container_to_back(cached_members_container(&[hwnd]));
        }
        let mut stack = cached_members_container(&[-1, 31, 32]);
        stack.focus_window(1);
        work.monocle_container = Some(stack);
        work.monocle_container_restore_idx = Some(2);
        let mut restored = restore(work);
        assert_eq!(restored.resize_dimensions, vec![None; 3]);
        restored.reintegrate_monocle_container().unwrap();
        assert_eq!(restored.focused_container_idx(), 1);
        assert_eq!(restored.restore_focus_candidate().unwrap().hwnd, 31);
        assert_eq!(restored.containers().len(), 3);
    }

    #[test]
    fn maximized_window_can_return_to_the_end_or_an_empty_workspace() {
        for count in 0..=2 {
            let mut work = Workspace::default();
            work.add_container_to_back(cached_members_container(&[TAB_PROXY]));
            for hwnd in 1..=count {
                work.add_container_to_back(cached_members_container(&[hwnd]));
            }
            work.maximized_window = Some(Window { hwnd: 41 });
            work.maximized_window_restore_idx = Some(count as usize + 1);
            let mut restored = restore(work);
            restored.reintegrate_maximized_window().unwrap();
            assert_eq!(restored.focused_container_idx(), count as usize);
            assert_eq!(restored.restore_focus_candidate().unwrap().hwnd, 41);
            assert_eq!(restored.containers().len(), count as usize + 1);
        }
    }

    #[test]
    fn empty_modes_do_not_keep_restore_slots() {
        let mut work = Workspace::default();
        work.monocle_container = Some(cached_members_container(&[TAB_PROXY]));
        work.monocle_container_restore_idx = Some(0);
        work.maximized_window = Some(Window { hwnd: -1 });
        work.maximized_window_restore_idx = Some(0);
        let restored = restore(work);
        assert!(restored.monocle_container.is_none());
        assert!(restored.monocle_container_restore_idx.is_none());
        assert!(restored.maximized_window.is_none());
        assert!(restored.maximized_window_restore_idx.is_none());
        assert!(restored.restore_focus_candidate().is_none());
    }

    #[test]
    fn a_maximized_proxy_does_not_leave_its_previous_geometry() {
        let mut work = Workspace::default();
        work.maximized_window = Some(Window { hwnd: TAB_PROXY });
        work.maximized_window_restore_idx = Some(0);
        work.latest_layout.push(Rect::default());
        let restored = restore(work);
        assert!(restored.is_empty());
        assert!(restored.latest_layout.is_empty());
    }

    #[test]
    fn removing_a_maximized_float_returns_focus_to_the_remaining_tile() {
        let mut work = Workspace::default();
        work.add_container_to_back(cached_members_container(&[51]));
        work.layer = WorkspaceLayer::Floating;
        work.maximized_window = Some(Window { hwnd: TAB_PROXY });
        work.maximized_window_restore_idx = Some(0);
        assert_eq!(restore(work).restore_focus_candidate().unwrap().hwnd, 51);
    }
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
            #[cfg(ipc_device_id)]
            device_id: monitor.device_id.clone(),
            #[cfg(appearance)]
            appearance: None,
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
    let route = views[1].workspaces[0].selection.unwrap();
    assert_eq!(route.resolve_live(&wm, false), Some((1, 8)));
    assert_eq!(route.resolve(&wm), Some((1, 8)));
    let old = ipc_model::project(&wm);
    assert_eq!(old.live_workspaces(), [(0, 0), (1, 8)]);
    let events = ipc_model::events_between(&initial, &old);
    let (create, destroy) = if cfg!(legacy_global_names) {
        ("createworkspacev2>>19,19", "destroyworkspacev2>>11,11")
    } else {
        ("createworkspacev2>>19,9", "destroyworkspacev2>>11,1")
    };
    assert!(events.contains(&create.into()));
    assert!(events.contains(&destroy.into()));
    assert_eq!(events.iter().filter(|line| line.starts_with("createworkspacev2>>")).count(), 1);

    focus(&mut wm, 0x30).unwrap();
    assert_eq!(wm.monitors()[0].workspaces().len(), 1);
    assert_eq!(wm.monitors()[1].workspaces().len(), 10);
    assert_eq!(route.resolve_live(&wm, false), None);
    let events = ipc_model::events_between(&old, &ipc_model::project(&wm));
    let (destroy, create) = if cfg!(legacy_global_names) {
        ("destroyworkspacev2>>19,19", "createworkspacev2>>20,20")
    } else {
        ("destroyworkspacev2>>19,9", "createworkspacev2>>20,10")
    };
    assert!(events.contains(&destroy.into()));
    assert!(events.contains(&create.into()));
    focus(&mut wm, 0x39).unwrap();
    let new_views = snapshot(&mut wm);
    let new_route = new_views[1].workspaces[0].selection.unwrap();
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
    let expected = if cfg!(legacy_global_names) {
        ["destroyworkspace>>13", "destroyworkspacev2>>13,13"]
    } else {
        ["destroyworkspace>>3", "destroyworkspacev2>>13,3"]
    };
    assert_eq!(ipc_model::events_between(&occupied, &closed), expected);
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
    ws[4].workspace_config = Some(WorkspaceConfig::default());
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
