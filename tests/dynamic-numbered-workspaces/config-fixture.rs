// Source-composed config and keyboard/monitor probes. Only platform effects and
// dependent service endpoints are held; host.py inserts the real load, config
// parser, command admission, layout config and Monitor focus/ensure producers.
use std::sync::Arc;
struct Mutex<T>(std::sync::Mutex<T>);
impl<T> Mutex<T> {
    const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
    fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap_or_else(|error| error.into_inner()) }
    fn try_lock(&self) -> Option<std::sync::MutexGuard<'_, T>> {
        match self.0.try_lock() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::Poisoned(error)) => Some(error.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }
    fn try_lock_for(&self, _: std::time::Duration) -> Option<std::sync::MutexGuard<'_, T>> { Some(self.lock()) }
}
use std::sync::atomic::AtomicBool;
static ALT_TOO: AtomicBool = AtomicBool::new(false);
struct Mode;
impl Mode { fn set(&self, numbered: bool) { NUMBERED_WORKSPACES.store(numbered, Ordering::SeqCst); } }
static NUMBERED: Mode = Mode;
static CONFIGURED_BINDS: Mutex<Vec<Bind>> = Mutex::new(Vec::new());
static DEFAULT_CONTAINER_PADDING: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(3);
static DEFAULT_WORKSPACE_PADDING: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(4);
static PUBLICATIONS: AtomicU64 = AtomicU64::new(0);
static RULE_WRITES: AtomicU64 = AtomicU64::new(0);
static GLOBAL_RETILES: AtomicU64 = AtomicU64::new(0);
static RELOAD_CONFIG_INPUT: Mutex<Option<HyprConf>> = Mutex::new(None);
fn load_config() -> HyprConf { RELOAD_CONFIG_INPUT.lock().clone().unwrap() }
fn config_path() -> PathBuf { PathBuf::from(".") }
struct WorkspaceMatchingRule { monitor_index: usize, workspace_index: usize, matching_rule: (), initial_only: bool }
type MatchingRule = WorkspaceMatchingRule;
static WORKSPACE_MATCHING_RULES: Mutex<Vec<MatchingRule>> = Mutex::new(Vec::new());
mod niri {
    #[derive(Default)] pub struct NiriConfig;
    pub fn mode() -> bool { false }
    pub fn set_config(_: NiriConfig) {}
}
mod progman { pub fn ensure() {} }
mod game_mode { pub fn active() -> bool { false } }
mod actions { pub fn configure(_: &super::HyprConf) {} }
mod monitors { pub fn apply(_: &super::HyprConf) {} }
mod window_manager {
    use std::sync::atomic::AtomicBool;
    pub static WARP_ON_WORKSPACE_CHANGE: AtomicBool = AtomicBool::new(false);
}
mod looks {
    use std::sync::mpsc::{Receiver, Sender};
    pub static ANIM_OVERRIDE: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
    pub static HOLD_APPLY: super::Mutex<Option<(Sender<()>, Receiver<()>)>> = super::Mutex::new(None);
    pub fn apply(_: &super::Arc<super::Mutex<super::WindowManager>>, _: &super::HyprConf) {
        let hold = HOLD_APPLY.lock().take();
        if let Some((entered, resume)) = hold {
            entered.send(()).unwrap();
            resume.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        }
    }
}
mod state {
    use super::{Monitor, Ring};
    pub struct State { pub(super) monitors: Ring<Monitor> }
    impl From<&super::WindowManager> for State { fn from(wm: &super::WindowManager) -> Self { Self { monitors: wm.monitors.clone() } } }
}
use state::State;
use std::env::temp_dir;
mod monitor_reconciliator {
    use super::*;
    #[cfg(not(reconcile_cache))]
    pub(super) static MONITOR_CACHE: std::sync::OnceLock<Mutex<HashMap<String, Monitor>>> = std::sync::OnceLock::new();
    #[cfg(reconcile_cache)]
    pub(super) static MONITOR_CACHE: std::sync::OnceLock<Mutex<MonitorCache>> = std::sync::OnceLock::new();
    CACHED_CAPACITY_BODY
}
mod binds {
    pub(crate) use super::{alt_variants, current_binds, set_binds};
    pub fn exec(_: &str) { unreachable!() }
}
mod conf { pub(crate) use super::{Bind, HyprConf}; }
mod rules {
    use super::{HyprConf, SocketMessage};
    static WORKSPACE_RULES: super::Lock<Vec<WorkspaceRule>> = super::Lock(super::RwLock::new(Vec::new()));
    WORKSPACE_RULE_PRODUCERS
    pub fn set_rules(_: &[super::WindowRule], workspace_rules: Vec<WorkspaceRule>) -> usize {
        *WORKSPACE_RULES.write() = workspace_rules;
        super::RULE_WRITES.fetch_add(1, super::Ordering::SeqCst); 0
    }
    pub fn add_rules(_: &[super::WindowRule]) { unreachable!() }
}
mod komorebi_layouts { pub const MAX_RATIOS: usize = 4; }
mod core {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum DefaultLayout { BSP, Rows, Scrolling, RightMainVerticalStack, HorizontalStack, UltrawideVerticalStack, VerticalStack }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Layout { Default(DefaultLayout) }
    impl Default for Layout { fn default() -> Self { Self::Default(DefaultLayout::BSP) } }
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct LayoutOptions {
        pub scrolling: Option<()>, pub grid: Option<()>,
        pub column_ratios: Option<[Option<f32>; super::komorebi_layouts::MAX_RATIOS]>,
        pub row_ratios: Option<()>, pub dwindle: Option<Dwindle>,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Dwindle { pub split_width_multiplier: Option<f32>, pub default_ratio: Option<f32> }
}
use core::{DefaultLayout, Layout};
#[derive(Debug, Clone, PartialEq)] enum WindowKind { Single, Stack, Monocle, Floating, Unfocused }
impl WindowManager {
    fn retile_all(&mut self, _: bool) -> Result<()> {
        GLOBAL_RETILES.fetch_add(1, Ordering::SeqCst);
        for monitor in self.monitors_mut() { monitor.update_focused_workspace(None)?; }
        Ok(())
    }
}
impl WindowManager {
    fn process_command(&mut self, message: SocketMessage, _: impl std::io::Write) -> Result<()> {
        let wm = self;
        match message {
            SocketMessage::ContainerPadding(m, w, value) => wm.monitors_mut()[m].workspaces_mut()[w].container_padding = Some(value),
            SocketMessage::WorkspacePadding(m, w, value) => wm.monitors_mut()[m].workspaces_mut()[w].workspace_padding = Some(value),
            SocketMessage::WorkspaceName(m, w, name) => wm.monitors_mut()[m].workspaces_mut()[w].name = Some(name),
            SocketMessage::WorkspaceLayout(m, w, layout) => wm.monitors_mut()[m].workspaces_mut()[w].layout = core::Layout::Default(layout),
            _ => unreachable!("test config supplies only per-workspace messages"),
        }
        Ok(())
    }
}
mod process_command {
    use super::*;
    use std::time::Duration;
    // Config messages never reserve a foreground HWND. Reject other commands
    // rather than granting them a lifecycle admission in the host adapter.
    fn admit_lifecycle_command(_: &mut WindowManager, message: &SocketMessage) -> Result<Option<()>> {
        match message {
            SocketMessage::ContainerPadding(..) | SocketMessage::WorkspacePadding(..)
            | SocketMessage::WorkspaceName(..) | SocketMessage::WorkspaceLayout(..) => Ok(None),
            _ => unreachable!("unexpected config command: {message:?}"),
        }
    }
    impl WindowManager {
        fn process_command_from(&mut self, message: SocketMessage, reply: impl std::io::Write,
            selected: Option<isize>, revision: Option<u64>, target: Option<()>) -> Result<()> {
            assert_eq!((selected, revision, target), (None, None, None));
            self.process_command(message, reply)
        }
    }
    static LATEST_WORKSPACE_FOCUS: AtomicU64 = AtomicU64::new(0);
    static LATEST_OTHER_COMMAND: AtomicU64 = AtomicU64::new(0);
    fn superseded_workspace_focus(_: &SocketMessage) -> Option<u64> { None }
    RUN_COMMAND_BODY
}
fn fresh_workspace() -> Workspace {
    let mut workspace = Workspace::default();
FRESH_DEFAULT_FIELDS
    workspace
}

#[test]
fn config_reload_refuses_oversized_active_occupied_or_configured_legacy_routes() {
    const LEGACY: &str = "bind = ALT, 9, workspace, 11";
    let legacy = HyprConf::parse_str(LEGACY, Path::new("."));
    let opt_in = HyprConf::parse_str("general:dynamic_numbered_workspaces = true", Path::new("."));
    for legacy_role in 0..3 {
        NUMBERED.set(false);
        let wm = Arc::new(Mutex::new(fixture()));
        let _ = load_fixture(&wm, &legacy);
        {
            let mut manager = wm.lock();
            let monitor = &mut manager.monitors_mut()[0];
            monitor.focus_workspace(10).unwrap();
            if legacy_role != 0 { monitor.focus_workspace(0).unwrap(); }
            if legacy_role == 1 { monitor.workspaces_mut()[10].floating_windows_mut().push_back(Window { hwnd: 91 }); }
            if legacy_role == 2 { monitor.workspaces_mut()[10].name = Some("kept".into()); }
        }
        let published = PUBLICATIONS.load(Ordering::SeqCst);
        let rules = RULE_WRITES.load(Ordering::SeqCst);
        *RELOAD_CONFIG_INPUT.lock() = Some(opt_in.clone());
        let _ = reload(&wm);
        assert!(!numbered_workspaces(), "reload enabled numbered mode on an oversized legacy route");
        assert_eq!(PUBLICATIONS.load(Ordering::SeqCst), published);
        assert_eq!(RULE_WRITES.load(Ordering::SeqCst), rules);
        let mut guard = wm.lock();
        focus(&mut guard, 0x39).unwrap();
        assert_eq!(guard.monitors()[0].focused_workspace_idx(), 10);
        if legacy_role == 1 { assert_eq!(guard.monitors()[0].workspaces()[10].floating_windows()[0].hwnd, 91); }
        if legacy_role == 2 { assert_eq!(guard.monitors()[0].workspaces()[10].name.as_deref(), Some("kept")); }
    }
}

#[test]
fn config_reload_refuses_late_monitor_cache_or_future_legacy_rule() {
    let conf = HyprConf::parse_str("general:dynamic_numbered_workspaces = true", Path::new("."));
    for cached in [true, false] {
        NUMBERED.set(false);
        let cache = monitor_reconciliator::MONITOR_CACHE.get_or_init(|| Mutex::new(Default::default()));
        if cached {
            let mut display = Monitor::default();
            display.focus_workspace(10).unwrap();
            #[cfg(reconcile_cache)]
            cache.lock().entries.insert("disconnected".into(), detached(display));
            #[cfg(not(reconcile_cache))]
            cache.lock().insert("disconnected".into(), display);
        } else {
            WORKSPACE_MATCHING_RULES.lock().push(MatchingRule { monitor_index: 0, workspace_index: 10, matching_rule: (), initial_only: false });
        }
        let wm = Arc::new(Mutex::new(fixture()));
        *RELOAD_CONFIG_INPUT.lock() = Some(conf.clone());
        let _ = reload(&wm);
        #[cfg(reconcile_cache)]
        cache.lock().entries.clear();
        #[cfg(not(reconcile_cache))]
        cache.lock().clear();
        WORKSPACE_MATCHING_RULES.lock().clear();
        assert!(!numbered_workspaces(), "reload accepted a route it will not be able to publish");
    }
}

#[cfg(display_layouts)]
fn physical_displays() -> Arc<Mutex<WindowManager>> {
    NUMBERED.set(false);
    let wm = Arc::new(Mutex::new(fixture()));
    {
        let mut manager = wm.lock();
        manager.monitors_mut()[0].device_id = "PANEL-PATH-A".into();
        manager.monitors_mut()[0].serial_number_id = Some("Maker:Portrait:007".into());
        manager.monitors_mut()[1].device_id = "PANEL-PATH-B".into();
        manager.display_layout_inventory = vec![
            display_layout::Identity { handle: 11, device: "PANEL-PATH-A".into(), serial: Some("Maker:Portrait:007".into()) },
            display_layout::Identity { handle: 22, device: "PANEL-PATH-B".into(), serial: None },
        ];
    }
    wm
}

#[test]
#[cfg(display_layouts)]
fn scoped_defaults_apply_to_existing_and_fresh_numbered_workspaces() {
    let wm = physical_displays();
    let config = parse(r"
        general:dynamic_numbered_workspaces = true
        general:layout = dwindle
        aether {
            display_layout {
                serial:Maker:Portrait:007 = rows
                device:panel-path-b = scrolling
            }
        }
    ");
    load_fixture(&wm, &config).unwrap();
    let mut manager = wm.lock();
    assert_eq!(manager.monitors()[0].workspaces()[0].layout, core::Layout::Default(DefaultLayout::Rows));
    assert_eq!(manager.monitors()[1].workspaces()[0].layout, core::Layout::Default(DefaultLayout::Scrolling));
    focus(&mut manager, 0x39).unwrap();
    assert_eq!(manager.monitors()[0].workspaces()[8].layout, core::Layout::Default(DefaultLayout::Rows));
    assert_eq!(manager.monitors()[1].focused_workspace_idx(), 0);
}

#[test]
#[cfg(display_columns)]
fn display_reload_column_only_change_retiles_the_focused_slot_on_its_display() {
    let wm = physical_displays();
    let config = |layout: &str| parse(&format!("{BASE_LAYOUTS}\n\
        aether:display_layout:serial:Maker:Portrait:007 = {layout}\n\
        aether:display_layout:device:PANEL-PATH-B = scrolling, 2"));
    load_fixture(&wm, &config("scrolling, 3")).unwrap();
    let peer_retiles = {
        let mut manager = wm.lock();
        assert_eq!(manager.monitors()[0].workspaces()[0].display_scrolling_columns, Some(3));
        focus(&mut manager, 0x39).unwrap();
        assert_eq!(manager.monitors()[0].workspaces()[8].display_scrolling_columns, Some(3));
        manager.monitors()[1].workspaces()[0].layout_retiles
    };
    for (layout, columns, retiles) in [("scrolling, 4", Some(4), 1), ("scrolling, 4", Some(4), 1), ("scrolling", None, 2)] {
        *RELOAD_CONFIG_INPUT.lock() = Some(config(layout));
        reload(&wm).unwrap();
        let manager = wm.lock();
        let slots = manager.monitors()[0].workspaces();
        assert_eq!(slots[0].display_scrolling_columns, columns);
        assert_eq!(slots[8].display_scrolling_columns, columns);
        assert_eq!(slots[8].layout_retiles, retiles);
        let peer = &manager.monitors()[1].workspaces()[0];
        assert_eq!(peer.display_scrolling_columns, Some(2));
        assert_eq!(peer.layout_retiles, peer_retiles);
    }
}

// The real config/refresh path chooses the workspace. Only the native placement
// result is injected; record its effective layout after successful settlement.
static DISPLAY_PLACEMENTS: Mutex<Vec<(String, Layout)>> = Mutex::new(Vec::new());
static FAIL_DISPLAY_PLACEMENT: Mutex<Option<String>> = Mutex::new(None);
fn fixture_display_placement(workspace: &Workspace) -> Result<()> {
    if let Some(name) = &workspace.name {
        if FAIL_DISPLAY_PLACEMENT.lock().as_ref() == Some(name) {
            return Err("fixture placement failed".into());
        }
        DISPLAY_PLACEMENTS.lock().push((name.clone(), workspace.layout));
    }
    Ok(())
}

#[test]
#[cfg(display_layouts)]
fn display_reload_revokes_deleted_rule_without_granting_new_alias_on_withheld_inventory() {
    let wm = physical_displays();
    let b = "\naether:display_layout:device:PANEL-PATH-B = scrolling";
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}{b}"))).unwrap();
    let inventory = {
        let mut manager = wm.lock();
        let a = &mut manager.monitors_mut()[0];
        a.ensure_workspace_count(2);
        a.workspaces_mut()[1].set_explicit_layout(Layout::Default(DefaultLayout::Rows));
        std::mem::take(&mut manager.display_layout_inventory)
    };
    let peer = wm.lock().monitors()[1].workspaces()[0].layout_retiles;
    // Same physical panel and layout, but the replacement selector was never admitted.
    let next = parse(&format!("{BASE_LAYOUTS}{b}\naether:display_layout:device:PANEL-PATH-A = rows"));
    load_fixture(&wm, &next).unwrap();
    {
        let mut manager = wm.lock();
        let a = &mut manager.monitors_mut()[0];
        assert_eq!(a.display_layout_default, None, "deleted selector still owns the monitor");
        assert_eq!(a.workspaces()[0].layout, Layout::Default(DefaultLayout::BSP));
        assert_eq!(a.fresh_workspace().layout, Layout::Default(DefaultLayout::BSP));
        assert_eq!(a.workspaces()[1].layout_source, display_layout::WorkspaceLayoutSource::Explicit);
        assert_eq!(a.workspaces()[1].layout, Layout::Default(DefaultLayout::Rows));
        assert_eq!(manager.monitors()[1].display_layout_default, Some(DefaultLayout::Scrolling));
        assert_eq!(manager.monitors()[1].workspaces()[0].layout_retiles, peer);
        manager.display_layout_inventory = inventory;
        refresh_display_layouts(&mut manager, true);
        assert_eq!(manager.monitors()[0].display_layout_default, Some(DefaultLayout::Rows));
        manager.display_layout_inventory.clear();
    }
    load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
    assert!(wm.lock().monitors().iter().all(|m| m.display_layout_default.is_none()));
}

#[test]
#[cfg(display_layouts)]
fn display_reload_retries_only_failed_placement_until_success() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
    {
        let mut manager = wm.lock();
        for (m, name) in manager.monitors_mut().iter_mut().zip(["retry", "settled"]) {
            m.workspaces_mut()[0].name = Some(name.into());
        }
    }
    let scoped = parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}\naether:display_layout:device:PANEL-PATH-B = scrolling"));
    *RELOAD_CONFIG_INPUT.lock() = Some(scoped);
    DISPLAY_PLACEMENTS.lock().clear();
    *FAIL_DISPLAY_PLACEMENT.lock() = Some("retry".into());
    let first = reload(&wm);
    let second = reload(&wm);
    *FAIL_DISPLAY_PLACEMENT.lock() = None;
    reload(&wm).unwrap();
    reload(&wm).unwrap();
    assert_eq!(&*DISPLAY_PLACEMENTS.lock(), &[("settled".into(), Layout::Default(DefaultLayout::Scrolling)),
        ("retry".into(), Layout::Default(DefaultLayout::Rows))], "did not settle only the missed placement");
    assert!(first.is_err() && second.is_err(), "unfinished placement reported success");
    let manager = wm.lock();
    assert_eq!(manager.monitors()[0].workspaces()[0].layout_retiles, 3);
    assert_eq!(manager.monitors()[1].workspaces()[0].layout_retiles, 1);
}

#[test]
#[cfg(display_layouts)]
fn display_reload_failed_removal_uses_current_manual_layout_and_never_retargets_a_replacement() {
    for replace_workspace in [false, true] {
        let wm = physical_displays();
        load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
        {
            let mut manager = wm.lock();
            manager.monitors_mut()[0].workspaces_mut()[0].name = Some("failed removal".into());
            manager.monitors_mut()[1].workspaces_mut()[0].set_explicit_layout(Layout::Default(DefaultLayout::HorizontalStack));
        }
        DISPLAY_PLACEMENTS.lock().clear();
        *RELOAD_CONFIG_INPUT.lock() = Some(parse(BASE_LAYOUTS));
        *FAIL_DISPLAY_PLACEMENT.lock() = Some("failed removal".into());
        let failed = reload(&wm);
        *FAIL_DISPLAY_PLACEMENT.lock() = None;
        let global = GLOBAL_RETILES.load(Ordering::SeqCst);
        {
            let mut manager = wm.lock();
            let w = &mut manager.monitors_mut()[0].workspaces_mut()[0];
            if replace_workspace { *w = w.clone(); }
            w.set_explicit_layout(Layout::Default(DefaultLayout::VerticalStack));
        }
        reload(&wm).unwrap();
        assert!(failed.is_err());
        let expected = if replace_workspace { vec![] } else { vec![("failed removal".into(), Layout::Default(DefaultLayout::VerticalStack))] };
        assert_eq!(*DISPLAY_PLACEMENTS.lock(), expected);
        assert_eq!(GLOBAL_RETILES.load(Ordering::SeqCst), global, "local recovery retiled an unrelated monitor");
        let manager = wm.lock();
        assert_eq!(manager.monitors()[1].workspaces()[0].layout, Layout::Default(DefaultLayout::HorizontalStack));
    }
}

#[test]
fn reload_removed_workspace_gap_restores_configured_global_gap() {
    for scope in ["", ROWS_ON_A] {
        #[cfg(not(display_layouts))] if !scope.is_empty() { continue; }
        let wm = Arc::new(Mutex::new(fixture()));
        #[cfg(display_layouts)] let wm = if scope.is_empty() { wm } else { physical_displays() };
        let base = format!("{BASE_LAYOUTS}{scope}\ngeneral:gaps_out = 8");
        let remaining = "\nworkspace = 11, gapsin:13";
        let dir = temp_dir().join(format!("aether-gap-removal-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("hyprland.conf");
        std::fs::write(&path, format!("{base}\nworkspace = 1, gapsin:21, gapsout:25{remaining}")).unwrap();
        load_fixture(&wm, &HyprConf::load(&path)).unwrap();
        let gaps = |manager: &WindowManager, m: usize| {
            let w = &manager.monitors()[m].workspaces()[0];
            (w.container_padding, w.workspace_padding)
        };
        assert_eq!(gaps(&wm.lock(), 0), (Some(21), Some(25)));
        #[cfg(display_layouts)] if !scope.is_empty() {
            let mut manager = wm.lock();
            manager.set_workspace_layout_default(0, 0, DefaultLayout::HorizontalStack).unwrap();
            manager.set_workspace_layout_default(1, 0, DefaultLayout::VerticalStack).unwrap();
        }
        std::fs::write(&path, format!("{base}{remaining}")).unwrap();
        *RELOAD_CONFIG_INPUT.lock() = Some(HyprConf::load(&path));
        std::fs::remove_dir_all(&dir).unwrap();
        reload(&wm).unwrap();
        let manager = wm.lock();
        assert_eq!(gaps(&manager, 0), (Some(7), Some(8)), "removed gap on scope {scope:?}");
        assert_eq!(gaps(&manager, 1), (Some(13), Some(8)));
        #[cfg(display_layouts)] if !scope.is_empty() {
            assert_eq!(manager.monitors()[0].workspaces()[0].layout, Layout::Default(DefaultLayout::HorizontalStack));
            assert_eq!(manager.monitors()[1].workspaces()[0].layout, Layout::Default(DefaultLayout::VerticalStack));
        }
    }
}

const BASE_LAYOUTS: &str = "general:dynamic_numbered_workspaces = true\ngeneral:layout = dwindle\ngeneral:gaps_in = 7";
const ROWS_ON_A: &str = "\naether:display_layout:serial:Maker:Portrait:007 = rows";

#[test]
#[cfg(display_layouts)]
fn scoped_reload_preserves_explicit_choices_and_does_not_retile_or_reset_unconfigured_peers() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
    let resize = vec![Some(Rect { right: 18, bottom: 23, ..Default::default() })];
    {
        let mut manager = wm.lock();
        let peer = &mut manager.monitors_mut()[1].workspaces_mut()[0];
        peer.set_explicit_layout(Layout::Default(DefaultLayout::VerticalStack));
        peer.container_padding = Some(24);
        peer.resize_dimensions = resize.clone();
        manager.monitors_mut()[0].workspaces_mut()[0].resize_dimensions = resize.clone();
    }
    let global = GLOBAL_RETILES.load(Ordering::SeqCst);
    let scoped = parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"));
    load_fixture(&wm, &scoped).unwrap();
    {
        let mut manager = wm.lock();
        let work = &mut manager.monitors_mut()[0].workspaces_mut()[0];
        assert_eq!(work.layout, Layout::Default(DefaultLayout::Rows));
        assert_eq!(work.layout_retiles, 1);
        assert_eq!(work.resize_dimensions, resize);
        // A choice equal to the inherited layout is still explicit.
        work.set_explicit_layout(Layout::Default(DefaultLayout::Rows));
        work.floating_windows_mut().push_back(Window { hwnd: 912 });
        focus(&mut manager, 0x39).unwrap();
        manager.monitors_mut()[0].workspaces_mut()[8].set_explicit_layout(Layout::Default(DefaultLayout::VerticalStack));
        focus(&mut manager, 0x31).unwrap(); // retires the empty slot 9
        focus(&mut manager, 0x39).unwrap();
        assert_eq!(manager.monitors()[0].workspaces()[8].layout, Layout::Default(DefaultLayout::Rows));
    }
    load_fixture(&wm, &scoped).unwrap();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{}", ROWS_ON_A.replace("rows", "scrolling")))).unwrap();
    assert_eq!(GLOBAL_RETILES.load(Ordering::SeqCst), global);
    {
        let manager = wm.lock();
        let first = &manager.monitors()[0];
        assert_eq!(first.focused_workspace_idx(), 8);
        assert_eq!(first.workspaces()[0].layout, Layout::Default(DefaultLayout::Rows));
        assert_eq!(first.workspaces()[0].floating_windows()[0].hwnd, 912);
        assert_eq!(first.workspaces()[8].layout, Layout::Default(DefaultLayout::Scrolling));
        assert_eq!(first.workspaces()[8].layout_retiles, 1);
        let peer = &manager.monitors()[1].workspaces()[0];
        assert_eq!(peer.layout, Layout::Default(DefaultLayout::VerticalStack));
        assert_eq!(peer.container_padding, Some(24));
        assert_eq!(peer.resize_dimensions, resize);
        assert_eq!(peer.layout_retiles, 0);
    }
    load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
    let manager = wm.lock();
    assert_eq!(manager.monitors()[0].workspaces()[8].layout, Layout::Default(DefaultLayout::BSP));
    assert_eq!(manager.monitors()[0].workspaces()[0].layout, Layout::Default(DefaultLayout::Rows));
    assert_eq!(manager.monitors()[1].workspaces()[0].layout, Layout::Default(DefaultLayout::VerticalStack));
}

#[test]
#[cfg(display_layouts)]
fn physical_defaults_do_not_enable_numbered_navigation_or_retarget_moves() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("general:layout = dwindle{ROWS_ON_A}"))).unwrap();
    assert!(!numbered_workspaces());
    assert!(matching(Trigger::Key(0x39), ALT, false).is_empty());
    let mut manager = wm.lock();
    let target = &mut manager.monitors_mut()[0];
    target.workspaces_mut()[0].floating_windows_mut().push_back(Window { hwnd: 712 });
    target.move_container_to_workspace_from(8, false, None, Some(712)).unwrap();
    assert_eq!(target.focused_workspace_idx(), 0);
    assert_eq!(target.workspaces()[8].layout, Layout::Default(DefaultLayout::Rows));
    assert_eq!(target.workspaces()[8].floating_windows()[0].hwnd, 712);
    target.workspaces_mut()[0].add_container_to_back(Container { windows: Ring { entries: [Window { hwnd: 713 }].into(), focused: 0 }, locked: false });
    target.move_container_to_workspace_from(9, false, None, Some(713)).unwrap();
    assert_eq!(target.workspaces()[9].layout, Layout::Default(DefaultLayout::Rows));
    assert_eq!(target.workspaces()[9].containers()[0].windows()[0].hwnd, 713);
    assert_eq!(manager.monitors()[1].workspaces().len(), 1);
}

#[test]
#[cfg(display_layouts)]
fn ambiguous_physical_aliases_never_select_a_default() {
    let wm = physical_displays();
    let alias = "\naether:display_layout:device:PANEL-PATH-A = scrolling";
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}{alias}"))).unwrap();
    // Two different uniquely observed aliases of one monitor disagree.
    assert_eq!(wm.lock().monitors()[0].workspaces()[0].layout, Layout::Default(DefaultLayout::BSP));
    {
        let mut manager = wm.lock();
        manager.display_layout_inventory[1].serial = Some("Maker:Portrait:007".into());
        refresh_display_layouts(&mut manager, true);
        // The serial is now ambiguous, but the independently unique device works.
        assert_eq!(manager.monitors()[0].workspaces()[0].layout, Layout::Default(DefaultLayout::Scrolling));
        assert_eq!(manager.monitors()[1].workspaces()[0].layout, Layout::Default(DefaultLayout::BSP));
        manager.display_layout_inventory[1].device = "panel-path-a".into();
        refresh_display_layouts(&mut manager, true);
        assert_eq!(manager.monitors()[0].workspaces()[0].layout, Layout::Default(DefaultLayout::BSP));
    }
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}\naether:display_layout:device:DISPLAY1 = rows"))).unwrap();
    assert_eq!(wm.lock().monitors()[0].workspaces()[0].layout, Layout::Default(DefaultLayout::BSP));
}

#[test]
#[cfg(display_layouts)]
fn malformed_or_duplicate_sourced_selectors_are_atomic_reload_refusals() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    *config_ipc::WM.lock() = Some(wm.clone());
    let publications = PUBLICATIONS.load(Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("aether-layout-config-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("display.conf"), "aether:display_layout:device:panel-path-b = rows\n").unwrap();
    std::fs::write(path.join("root.conf"), "aether:display_layout:device:PANEL-PATH-B = scrolling\nsource = display.conf\n").unwrap();
    let duplicate = HyprConf::load(&path.join("root.conf"));
    std::fs::write(path.join("root.conf"), "general:layout = scrolling\nsource = missing.conf\n").unwrap();
    let missing_fragment = HyprConf::load(&path.join("root.conf"));
    std::fs::remove_dir_all(&path).unwrap();
    assert_eq!(duplicate.files.len(), 2);
    assert!(duplicate.errors.is_empty());
    *RELOAD_CONFIG_INPUT.lock() = Some(duplicate);
    assert_eq!(config_ipc::request("reload", ""), "error: aether:display_layout: duplicate display selector");
    *RELOAD_CONFIG_INPUT.lock() = Some(missing_fragment);
    assert_eq!(config_ipc::request("reload", ""), "error: display layout config refused: Hypr config has parse or source errors");
    for bad in ["serial: = rows", "device:UNKNOWN = rows", "model:PANEL-PATH-A = rows", "device:PANEL-PATH-A = grid"] {
        let invalid = parse(&format!("general:layout = scrolling\naether:display_layout:{bad}"));
        assert!(load_fixture(&wm, &invalid).is_err(), "admitted {bad}");
    }
    assert!(apply_keyword(&wm, "aether:display_layout:device:PANEL-PATH-A", "scrolling").is_err());
    assert_eq!(PUBLICATIONS.load(Ordering::SeqCst), publications);
    assert_eq!(accepted_option("general:layout").as_deref(), Some("dwindle"));
    let mut manager = wm.lock();
    focus(&mut manager, 0x39).unwrap();
    assert_eq!(manager.monitors()[0].workspaces()[8].layout, Layout::Default(DefaultLayout::Rows));
}

#[test]
#[cfg(display_layouts)]
fn reconnect_readopts_only_proven_scoped_rings_and_updates_inheriting_slots() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    let mut manager = wm.lock();
    let mut disconnected = manager.monitors_mut().pop_front().unwrap();
    disconnected.ensure_workspace_count(2);
    disconnected.workspaces_mut()[0].set_explicit_layout(Layout::Default(DefaultLayout::VerticalStack));
    disconnected.workspaces_mut()[0].floating_windows_mut().push_back(Window { hwnd: 731 });
    let mut cache = HashMap::new();
    cache.insert("Maker:Portrait:007".into(), detached(disconnected));
    drop(manager);
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{}", ROWS_ON_A.replace("rows", "scrolling")))).unwrap();
    let mut manager = wm.lock();
    manager.display_layout_inventory[0].handle = 111;
    manager.display_layout_inventory[0].device = "ANOTHER-PANEL-PORT".into();
    let mut returned = Monitor { id: 111, device_id: "ANOTHER-PANEL-PORT".into(), serial_number_id: Some("Maker:Portrait:007".into()), ..Default::default() };
    let scope = manager.display_layout_rules.resolve(&manager.display_layout_inventory, returned.id, &returned.device_id, returned.serial_number_id.as_deref());
    assert_eq!(scope, Some(DefaultLayout::Scrolling));
    let (key, cached) = cached_ring_for_display(&cache, &manager.display_layout_inventory, &returned, scope).unwrap();
    assert_eq!(key, "Maker:Portrait:007");
    returned.workspaces = cached.monitor.workspaces.clone();
    refresh_cached_display_layout(&mut returned, scope);
    assert_eq!(returned.workspaces()[0].layout, Layout::Default(DefaultLayout::VerticalStack));
    assert_eq!(returned.workspaces()[0].floating_windows()[0].hwnd, 731);
    assert_eq!(returned.workspaces()[1].layout, Layout::Default(DefaultLayout::Scrolling));
    returned.ensure_workspace_count(3);
    assert_eq!(returned.workspaces()[2].layout, Layout::Default(DefaultLayout::Scrolling));
    // An untyped cache-key hit is insufficient when known physical data conflicts.
    let cached = cache.remove("Maker:Portrait:007").unwrap();
    cache.insert(returned.device_id.clone(), cached);
    manager.display_layout_inventory[0].serial = Some("different-known-serial".into());
    assert!(cached_ring_for_display(&cache, &manager.display_layout_inventory, &returned, scope).is_none());
    assert!(!display_layout::same_cached_display(&manager.display_layout_inventory, 22, "PANEL-PATH-B", None, "not-the-device", None));
}

fn apply_then_focus_fresh(layout: &str, settings: &str, numbered: bool) -> (Workspace, Workspace) {
    NUMBERED.set(false);
    let wm = Arc::new(Mutex::new(fixture()));
    let conf = HyprConf::parse_str(&format!("general:dynamic_numbered_workspaces = {numbered}\ngeneral:layout = {layout}\ngeneral:gaps_in = 7\ngeneral:gaps_out = 9 1 1 1\n{settings}"), Path::new("."));
    let _ = load_fixture(&wm, &conf);
    let mut manager = wm.lock();
    if numbered { focus(&mut manager, 0x30).unwrap(); }
    else { manager.monitors_mut()[0].focus_workspace(9).unwrap(); }
    let slots = manager.monitors()[0].workspaces();
    (slots[0].clone(), slots[9].clone())
}

#[test]
fn fresh_alt_zero_inherits_master_orientation_ratio_and_hypr_gaps() {
    let (initial, fresh) = apply_then_focus_fresh("master", "master:orientation = right\nmaster:mfact = 0.67", true);
    assert_eq!(initial.layout, core::Layout::Default(DefaultLayout::RightMainVerticalStack));
    assert_eq!(fresh.layout, initial.layout, "new Alt+0 slot lost master layout");
    assert_eq!(fresh.layout_options.unwrap().column_ratios.unwrap()[0], Some(0.67));
    assert_eq!((fresh.container_padding, fresh.workspace_padding), (Some(7), Some(9)));
}

#[test]
fn fresh_alt_zero_inherits_scrolling() {
    let (_, scroller) = apply_then_focus_fresh("scrolling", "", true);
    assert_eq!(scroller.layout, core::Layout::Default(DefaultLayout::Scrolling), "fresh scroller slot fell back to BSP");
}

#[test]
fn fresh_alt_zero_inherits_dwindle_options() {
    let (_, dwindle) = apply_then_focus_fresh("dwindle", "dwindle:split_width_multiplier = 1.5\ndwindle:default_split_ratio = 1.2", true);
    assert_eq!(dwindle.layout, core::Layout::Default(DefaultLayout::BSP));
    let options = dwindle.layout_options.and_then(|options| options.dwindle).expect("fresh BSP slot lost dwindle settings");
    assert_eq!((options.split_width_multiplier, options.default_ratio), (Some(1.5), Some(0.6)));
}

#[test]
fn off_mode_workspace_allocation_retains_legacy_defaults() {
    let (_, off) = apply_then_focus_fresh("master", "", false);
    assert_eq!(off.layout, core::Layout::Default(DefaultLayout::BSP));
    assert!(off.layout_options.is_none());
    assert_eq!((off.container_padding, off.workspace_padding), (Some(3), Some(4)));
}

fn parse(text: &str) -> HyprConf { HyprConf::parse_str(text, Path::new(".")) }

fn config_ipc_manager(initial: &str) -> Arc<Mutex<WindowManager>> {
    NUMBERED.set(false);
    let wm = Arc::new(Mutex::new(fixture()));
    *config_ipc::WM.lock() = Some(wm.clone());
    load_fixture(&wm, &parse(initial)).unwrap();
    wm
}

fn settings(workspace: &Workspace) -> (core::Layout, Option<i32>, Option<i32>, Option<f32>) {
    (workspace.layout, workspace.container_padding, workspace.workspace_padding,
        workspace.layout_options.and_then(|o| o.column_ratios).and_then(|r| r[0]))
}

#[test]
fn paused_reload_refuses_without_publishing_config() {
    let wm = config_ipc_manager("general:layout = scrolling\ngeneral:gaps_in = 5\nbind = ALT, 9, workspace, 3");
    let prior = settings(&wm.lock().monitors()[0].workspaces()[0]);
    let published = PUBLICATIONS.load(Ordering::SeqCst);
    let rules = RULE_WRITES.load(Ordering::SeqCst);
    wm.lock().is_paused = true;
    *RELOAD_CONFIG_INPUT.lock() = Some(parse("general:dynamic_numbered_workspaces = true\ngeneral:layout = dwindle\ngeneral:gaps_in = 17"));
    assert_eq!(config_ipc::request("reload", ""), "error: Hypr config refused: window manager is paused");
    assert!(reload(&wm).is_err());
    assert!(!numbered_workspaces());
    assert_eq!(matching(Trigger::Key(0x39), ALT, false)[0].arg, "3");
    assert_eq!(PUBLICATIONS.load(Ordering::SeqCst), published);
    assert_eq!(RULE_WRITES.load(Ordering::SeqCst), rules);
    assert_eq!(settings(&wm.lock().monitors()[0].workspaces()[0]), prior);
    wm.lock().is_paused = false;
    assert_eq!(config_ipc::request("reload", ""), "ok");
    let mut manager = wm.lock();
    focus(&mut manager, 0x30).unwrap();
    let slots = manager.monitors()[0].workspaces();
    let expected = (core::Layout::Default(DefaultLayout::BSP), Some(17), Some(4), None);
    assert_eq!(settings(&slots[0]), expected);
    assert_eq!(settings(&slots[9]), expected);
}

#[test]
fn layout_keywords_merge_last_accepted_config_for_existing_and_alt_zero() {
    let on_disk = "general:dynamic_numbered_workspaces = true\ngeneral:layout = scrolling\ngeneral:gaps_in = 7";
    let wm = config_ipc_manager(on_disk);
    *RELOAD_CONFIG_INPUT.lock() = Some(parse(on_disk));
    assert_eq!(config_ipc::request("keyword", "general:layout master"), "ok");
    assert_eq!(config_ipc::request("keyword", "master:mfact 0.67"), "ok");
    let mut manager = wm.lock();
    focus(&mut manager, 0x30).unwrap();
    let slots = manager.monitors()[0].workspaces();
    assert_eq!((slots[0].layout, slots[9].layout), (core::Layout::Default(DefaultLayout::VerticalStack), core::Layout::Default(DefaultLayout::VerticalStack)));
    let expected = (core::Layout::Default(DefaultLayout::VerticalStack), Some(7), Some(4), Some(0.67));
    assert_eq!(settings(&slots[0]), expected);
    assert_eq!(settings(&slots[9]), expected);
    drop(manager);
    assert_eq!(config_ipc::request("reload", ""), "ok");
    let manager = wm.lock();
    let slots = manager.monitors()[0].workspaces();
    assert_eq!(slots[0].layout, core::Layout::Default(DefaultLayout::Scrolling));
    assert_eq!(slots[9].layout, core::Layout::Default(DefaultLayout::Scrolling));
}

#[cfg(config_fragment)]
#[test]
fn mixed_keyword_and_lua_options_preserve_only_accepted_workspace_defaults() {
    let wm = config_ipc_manager("general:dynamic_numbered_workspaces = true\ngeneral:layout = scrolling");
    assert_eq!(config_ipc::request("keyword", "general:layout master"), "ok");
    let mut lua = HyprConf::default();
    lua.options.insert("master:mfact".into(), "0.67".into());
    assert_eq!(config_ipc::eval_options(lua.clone()), "ok");
    let accepted = accepted_config().options;
    assert_eq!(accepted["general:layout"], "master");
    assert_eq!(accepted["master:mfact"], "0.67");

    lua.options.insert("master:mfact".into(), "0.81".into());
    lua.options.insert("general:dynamic_numbered_workspaces".into(), "false".into());
    lua.exec.push("must not run".into());
    assert_eq!(config_ipc::eval_options(lua), "error: edit general:dynamic_numbered_workspaces in hyprland.conf and reload");
    assert_eq!(accepted_config().options, accepted);
    assert_eq!(config_ipc::request("keyword", "general:gaps_in 7"), "ok");
    let mut manager = wm.lock();
    focus(&mut manager, 0x30).unwrap();
    let slots = manager.monitors()[0].workspaces();
    let expected = (core::Layout::Default(DefaultLayout::VerticalStack), Some(7), Some(4), Some(0.67));
    assert_eq!(settings(&slots[0]), expected);
    assert_eq!(settings(&slots[9]), expected);
}

#[test]
fn paused_keyword_leaves_existing_and_fresh_workspace_settings_unchanged() {
    let on_disk = "general:dynamic_numbered_workspaces = true\ngeneral:layout = master\nmaster:mfact = 0.59\ngeneral:gaps_in = 7";
    let wm = config_ipc_manager(on_disk);
    *RELOAD_CONFIG_INPUT.lock() = Some(parse(on_disk));
    wm.lock().is_paused = true;
    let layout_result = config_ipc::request("keyword", "master:mfact 0.81");
    let gap_result = config_ipc::request("keyword", "general:gaps_out 21 1 1 1");
    wm.lock().is_paused = false;
    {
        let mut manager = wm.lock();
        focus(&mut manager, 0x30).unwrap();
        let slots = manager.monitors()[0].workspaces();
        let expected = (core::Layout::Default(DefaultLayout::VerticalStack), Some(7), Some(4), Some(0.59));
        assert_eq!(settings(&slots[0]), expected);
        assert_eq!(settings(&slots[9]), expected);
    }
    let refusal = "error: Hypr config refused: window manager is paused";
    assert_eq!(layout_result, refusal);
    assert_eq!(gap_result, refusal);
    assert_eq!(config_ipc::request("keyword", "general:gaps_out 21 1 1 1"), "ok");
    let mut manager = wm.lock();
    focus(&mut manager, 0x39).unwrap();
    let slots = manager.monitors()[0].workspaces();
    let expected = (core::Layout::Default(DefaultLayout::VerticalStack), Some(7), Some(21), Some(0.59));
    assert_eq!(settings(&slots[0]), expected);
    assert_eq!(settings(&slots[8]), expected);
}

#[test]
fn reload_serializes_a_competing_keyword() { verify_competing_config(false); }

#[test]
fn reload_serializes_a_competing_reload() { verify_competing_config(true); }

fn verify_competing_config(competing_reload: bool) {
    use std::{sync::mpsc, thread, time::Duration};
    {
        let on_disk = "general:dynamic_numbered_workspaces = true\ngeneral:layout = scrolling\ngeneral:gaps_in = 7";
        let wm = config_ipc_manager(on_disk);
        *RELOAD_CONFIG_INPUT.lock() = Some(parse("general:dynamic_numbered_workspaces = true\ngeneral:layout = master\nmaster:mfact = 0.57\ngeneral:gaps_in = 13"));
        let (entered_tx, entered) = mpsc::channel();
        let (resume, resume_rx) = mpsc::channel();
        *looks::HOLD_APPLY.lock() = Some((entered_tx, resume_rx));
        let first = thread::spawn(|| config_ipc::request("reload", ""));
        entered.recv_timeout(Duration::from_secs(3)).unwrap();
        let first_settings = (core::Layout::Default(DefaultLayout::VerticalStack), Some(13), Some(4), Some(0.57));
        assert_eq!(settings(&wm.lock().monitors()[0].workspaces()[0]), first_settings);
        if competing_reload {
            *RELOAD_CONFIG_INPUT.lock() = Some(parse("general:dynamic_numbered_workspaces = true\ngeneral:layout = master\nmaster:mfact = 0.67\ngeneral:gaps_in = 19"));
        }
        let (started_tx, started) = mpsc::channel();
        let (reply_tx, reply) = mpsc::channel();
        let second = thread::spawn(move || {
            started_tx.send(()).unwrap();
            let result = if competing_reload { config_ipc::request("reload", "") }
                else { config_ipc::request("keyword", "master:mfact 0.67") };
            reply_tx.send(result).unwrap();
        });
        started.recv_timeout(Duration::from_secs(3)).unwrap();
        let early_reply = reply.recv_timeout(Duration::from_millis(150));
        let while_held = settings(&wm.lock().monitors()[0].workspaces()[0]);
        resume.send(()).unwrap();
        assert_eq!(first.join().unwrap(), "ok");
        second.join().unwrap();
        assert_eq!(early_reply, Err(mpsc::RecvTimeoutError::Timeout), "competing config request completed while prior apply was held");
        assert_eq!(while_held, first_settings);
        assert_eq!(reply.recv().unwrap(), "ok");
        let mut manager = wm.lock();
        focus(&mut manager, 0x30).unwrap();
        let slots = manager.monitors()[0].workspaces();
        let expected = (first_settings.0, Some(if competing_reload { 19 } else { 13 }), Some(4), Some(0.67));
        assert_eq!(settings(&slots[0]), expected);
        assert_eq!(settings(&slots[9]), expected);
    }
}
