// Source-composed config and keyboard/monitor probes. Only platform effects and
// dependent service endpoints are held; host.py inserts the real load, config
// parser, command admission, layout config and Monitor focus/ensure producers.
use std::sync::Arc;
struct Mutex<T>(std::sync::Mutex<T>);
impl<T> Mutex<T> {
    const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
    fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap_or_else(|error| error.into_inner()) }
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
static RELOAD_CONFIG_INPUT: Mutex<Option<HyprConf>> = Mutex::new(None);
fn load_config() -> HyprConf { RELOAD_CONFIG_INPUT.lock().clone().unwrap() }
fn config_path() -> PathBuf { PathBuf::from(".") }
struct MatchingRule { monitor_index: usize, workspace_index: usize }
static WORKSPACE_MATCHING_RULES: Mutex<Vec<MatchingRule>> = Mutex::new(Vec::new());
mod niri {
    #[derive(Default)] pub struct NiriConfig;
    pub fn mode() -> bool { false }
    pub fn set_config(_: NiriConfig) {}
}
mod progman { pub fn ensure() {} }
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
    pub struct State;
    impl From<&super::WindowManager> for State { fn from(_: &super::WindowManager) -> Self { Self } }
}
mod monitor_reconciliator {
    use super::{HashMap, Monitor, Mutex};
    pub(super) static MONITOR_CACHE: std::sync::OnceLock<Mutex<HashMap<String, Monitor>>> = std::sync::OnceLock::new();
    CACHED_CAPACITY_BODY
}
mod binds { pub(crate) use super::{alt_variants, current_binds, set_binds}; }
mod conf { pub(crate) use super::{Bind, HyprConf}; }
mod rules {
    pub struct Rule { pub id: i64 }
    pub fn parse_workspace_rules(_: &super::HyprConf) -> Vec<Rule> { vec![] }
    pub fn set_rules(_: &[super::WindowRule], _: Vec<Rule>) -> usize { super::RULE_WRITES.fetch_add(1, super::Ordering::SeqCst); 0 }
    pub fn workspace_rule_messages() -> Vec<super::SocketMessage> { vec![] }
    pub fn add_rules(_: &[super::WindowRule]) { unreachable!() }
}
mod komorebi_layouts { pub const MAX_RATIOS: usize = 4; }
mod core {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum DefaultLayout { BSP, Scrolling, RightMainVerticalStack, HorizontalStack, UltrawideVerticalStack, VerticalStack }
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
use core::DefaultLayout;
#[derive(Debug, Clone, PartialEq)] enum WindowKind { Single, Stack, Monocle, Floating, Unfocused }
impl WindowManager { fn retile_all(&mut self, _: bool) -> Result<()> { Ok(()) } }
impl WindowManager {
    fn process_command(&mut self, message: SocketMessage, _: impl std::io::Write) -> Result<()> {
        let wm = self;
        match message {
            SocketMessage::ContainerPadding(m, w, value) => wm.monitors_mut()[m].workspaces_mut()[w].container_padding = Some(value),
            SocketMessage::WorkspacePadding(m, w, value) => wm.monitors_mut()[m].workspaces_mut()[w].workspace_padding = Some(value),
            SocketMessage::WorkspaceLayout(m, w, layout) => wm.monitors_mut()[m].workspaces_mut()[w].layout = core::Layout::Default(layout),
            _ => unreachable!("test config supplies only per-workspace messages"),
        }
        Ok(())
    }
}
mod process_command {
    use super::*;
    use std::time::Duration;
    mod eyre { pub use crate::color_eyre::Result; }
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
        let cache = monitor_reconciliator::MONITOR_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if cached {
            let mut display = Monitor::default();
            display.focus_workspace(10).unwrap();
            cache.lock().insert("disconnected".into(), display);
        } else {
            WORKSPACE_MATCHING_RULES.lock().push(MatchingRule { monitor_index: 0, workspace_index: 10 });
        }
        let wm = Arc::new(Mutex::new(fixture()));
        *RELOAD_CONFIG_INPUT.lock() = Some(conf.clone());
        let _ = reload(&wm);
        cache.lock().clear();
        WORKSPACE_MATCHING_RULES.lock().clear();
        assert!(!numbered_workspaces(), "reload accepted a route it will not be able to publish");
    }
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
