// Host inputs only. host.py composes the production connection-change arm,
// swap, cache, config writer and threshold selector into this test binary.
mod win32_display_data {
    #[derive(Clone)]
    pub struct Device {
        pub hmonitor: isize,
        pub device_path: String,
        pub device_name: String,
        pub serial_number_id: Option<String>,
        pub size: super::Rect,
        pub work_area_size: super::Rect,
    }
    #[derive(Debug)]
    pub struct Error;
    pub fn connected_displays_all() -> impl Iterator<Item = Result<Device, Error>> {
        super::OBSERVED.lock().clone().into_iter().map(Ok).chain(
            super::STARTUP_INCOMPLETE
                .swap(false, super::Ordering::SeqCst)
                .then_some(Err(Error)),
        )
    }
}
mod monitor {
    use super::*;
    pub fn new(
        id: isize,
        size: Rect,
        work_area_size: Rect,
        name: String,
        device: String,
        device_id: String,
        serial_number_id: Option<String>,
    ) -> Monitor {
        let mut monitor = Monitor {
            id,
            size,
            work_area_size,
            name,
            device,
            device_id,
            serial_number_id,
            ..Monitor::default()
        };
        monitor.ensure_workspace_count(1);
        monitor
    }
}
static DUPLICATE_MONITOR_SERIAL_IDS: Lock<Vec<String>> = Lock(RwLock::new(Vec::new()));
static DISPLAY_INDEX_PREFERENCES: Lock<BTreeMap<usize, String>> =
    Lock(RwLock::new(BTreeMap::new()));
static MONITOR_INDEX_PREFERENCES: Mutex<BTreeMap<usize, Rect>> = Mutex::new(BTreeMap::new());
use monitor_reconciliator::MONITOR_CACHE;
mod border_manager {
    pub fn send_notification(_: Option<isize>) {}
}
fn target_path(device_id: &str) -> String {
    let (model, port) = device_id
        .split_once('-')
        .expect("synthetic model-port device ID");
    format!("DISPLAY#{model}#{port}#fixture")
}
fn device(hmonitor: isize, path: &str, serial: Option<&str>) -> win32_display_data::Device {
    win32_display_data::Device {
        hmonitor,
        device_path: target_path(path),
        device_name: format!("synthetic-{hmonitor}"),
        serial_number_id: serial.map(str::to_owned),
        size: Rect::default(),
        work_area_size: Rect::default(),
    }
}
fn cache() -> &'static Mutex<MonitorCache> {
    monitor_reconciliator::MONITOR_CACHE.get_or_init(|| Mutex::new(MonitorCache::default()))
}
static STARTUP_INCOMPLETE: AtomicBool = AtomicBool::new(false);
static OBSERVED: Mutex<Vec<win32_display_data::Device>> = Mutex::new(Vec::new());
static FOCUS_LOADS: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());
static FAIL_FOCUS_LOAD_ON: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static PLACE_ATTEMPTS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static FAIL_PLACE_ON: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static HWND_OWNERS: Mutex<BTreeMap<isize, (u32, u32)>> = Mutex::new(BTreeMap::new());
static RESTORES: Mutex<Vec<isize>> = Mutex::new(Vec::new());
enum NotificationEvent {
    Monitor(()),
}
struct Notification {
    event: NotificationEvent,
    state: State,
}
static DELIVERED_AREAS: Mutex<Vec<(isize, Rect)>> = Mutex::new(Vec::new());
impl State {
    fn has_been_modified(&self, manager: &WindowManager) -> bool {
        self.monitors
            .entries
            .iter()
            .map(|m| (m.id, m.work_area_size))
            .ne(manager.monitors().iter().map(|m| (m.id, m.work_area_size)))
    }
}
fn notify_subscribers(notification: Notification, modified: bool) -> Result<()> {
    if modified {
        *DELIVERED_AREAS.lock() = notification
            .state
            .monitors
            .entries
            .iter()
            .map(|m| (m.id, m.work_area_size))
            .collect();
    }
    MONITOR_NOTICES.fetch_add(1, Ordering::SeqCst);
    Ok(())
}
static MONITOR_NOTICES: AtomicU64 = AtomicU64::new(0);
impl WindowsApi {
    fn window_thread_process_id(hwnd: isize) -> (u32, u32) {
        HWND_OWNERS.lock().get(&hwnd).copied().unwrap_or((1, 2))
    }
    fn monitor_from_window(hwnd: isize) -> isize {
        hwnd
    }
    fn monitor(handle: isize) -> Result<Monitor> {
        let (observed, _) = attached_display_devices(win32_display_data::connected_displays_all)?;
        observed
            .into_iter()
            .find(|monitor| monitor.id == handle)
            .ok_or_eyre("unobserved handle")
    }
    fn is_window(hwnd: isize) -> bool {
        hwnd > 0
    }
    fn restore_window(hwnd: isize) {
        RESTORES.lock().push(hwnd)
    }
}
fn connect(wm: &Mutex<WindowManager>, devices: Vec<win32_display_data::Device>) {
    connect_after_probe(wm, None, devices);
}
fn connect_after_probe(
    wm: &Mutex<WindowManager>,
    first: Option<Vec<win32_display_data::Device>>,
    devices: Vec<win32_display_data::Device>,
) {
    *OBSERVED.lock() = devices;
    let first = std::cell::RefCell::new(first);
    reconcile_fixture(wm, || {
        first
            .borrow_mut()
            .take()
            .unwrap_or_else(|| OBSERVED.lock().clone())
            .into_iter()
            .map(Ok)
            .collect::<Vec<_>>()
            .into_iter()
    })
    .unwrap();
}
fn named_slot(monitor: &mut Monitor, name: &str) {
    monitor.ensure_workspace_count(2);
    monitor.workspaces_mut()[1].name = Some(name.into());
    monitor.focus_workspace(1).unwrap();
}

#[test]
fn ownership_explicit_survives_reloads_after_scope_removal_but_inherited_accepts_global() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    {
        let mut manager = wm.lock();
        named_slot(&mut manager.monitors_mut()[0], "inherited");
        manager.monitors_mut()[0].workspaces_mut()[0].name = Some("manual".into());
        manager
            .set_workspace_layout_default(0, 0, DefaultLayout::Scrolling)
            .unwrap();
    }
    for global in [BASE_LAYOUTS, BASE_LAYOUTS, "general:layout = master"] {
        load_fixture(&wm, &parse(global)).unwrap();
        let manager = wm.lock();
        let target = &manager.monitors()[0];
        assert_eq!(target.display_layout_default, None);
        assert_eq!(
            target.workspaces()[0].layout,
            Layout::Default(DefaultLayout::Scrolling)
        );
        assert_eq!(
            target.workspaces()[0].layout_source,
            display_layout::WorkspaceLayoutSource::Explicit
        );
        let inherited = if global == BASE_LAYOUTS {
            DefaultLayout::BSP
        } else {
            DefaultLayout::VerticalStack
        };
        assert_eq!(target.workspaces()[1].layout, Layout::Default(inherited));
    }
}

#[test]
fn ownership_startup_incomplete_scope_keeps_legacy_config_but_not_numbered_or_scoped_rules() {
    let wm = physical_displays();
    *ACCEPTED_CONFIG.lock() = None;
    let input = parse(
        "general:dynamic_numbered_workspaces = true\ngeneral:gaps_in = 17\nbind = ALT, 9, exec, test-start\naether:display_layout {\ndevice:PANEL-PATH-A = rows",
    );
    assert!(input.unclosed_display_layout && !input.display_layout_entries.is_empty());
    assert!(load_fixture(&wm, &input).is_err());
    startup_fixture(wm.clone(), input);
    assert_eq!(accepted_option("general:gaps_in").as_deref(), Some("17"));
    assert_eq!(
        wm.lock().monitors()[0].workspaces()[0].container_padding,
        Some(17)
    );
    assert_eq!(
        matching(Trigger::Key(0x39), ALT, false)[0].arg,
        "test-start"
    );
    assert!(!numbered_workspaces());
    assert!(wm.lock().display_layout_rules.is_empty());
}

#[test]
fn ownership_geometry_retiles_only_changed_survivors_including_replacement() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    let updates = || {
        wm.lock()
            .monitors()
            .iter()
            .map(|m| {
                let w = &m.workspaces()[m.focused_workspace_idx()];
                w.topology_updates + w.layout_retiles
            })
            .collect::<Vec<_>>()
    };
    let mut a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    let b = device(22, "PANEL-PATH-B", None);
    let before = updates();
    a.work_area_size.left = 80;
    connect(&wm, vec![a.clone(), b.clone()]);
    assert_eq!(updates(), vec![before[0] + 1, before[1]]);
    connect(&wm, vec![a.clone(), b]);
    assert_eq!(updates(), vec![before[0] + 1, before[1]]);
    // A unique serial keeps A's ring across a port change. Both geometry and
    // its newly matching rule change during the same count-neutral replacement.
    load_fixture(
        &wm,
        &parse(&format!(
            "{BASE_LAYOUTS}{ROWS_ON_A}\naether:display_layout:device:NEW-A = scrolling"
        )),
    )
    .unwrap();
    a.device_path = target_path("NEW-A");
    a.size.right = 2400;
    connect(&wm, vec![a, device(55, "NEW-PORT", Some("replacement"))]);
    assert_eq!(updates()[0], before[0] + 2);
    // Conflicting serial and device rules remove the old Rows default.
    assert_eq!(
        wm.lock().monitors()[0].workspaces()[0].layout,
        Layout::Default(DefaultLayout::BSP)
    );
}

#[test]
fn ownership_failing_readoption_preserves_both_rings_at_shared_key() {
    let wm = physical_displays();
    named_slot(&mut wm.lock().monitors_mut()[0], "outgoing");
    let returned = cached_owner(44, "PANEL-PATH-A", Some("returning"), "incoming");
    cache().lock().entries = [("PANEL-PATH-A".into(), returned)].into_iter().collect();
    DISPLAY_INDEX_PREFERENCES
        .write()
        .insert(0, "PANEL-PATH-A".into());
    let mut peer = device(22, "PANEL-PATH-B", None);
    peer.work_area_size.right = 1200;
    let provider = || {
        vec![
            Ok(device(33, "PANEL-PATH-A", Some("returning"))),
            Ok(peer.clone()),
        ]
        .into_iter()
    };
    let peer_retiles = wm.lock().monitors()[1].workspaces()[0].layout_retiles;
    FAIL_FOCUS_LOAD_ON.store(33, Ordering::SeqCst);
    let result = reconcile_fixture(&wm, provider);
    DISPLAY_INDEX_PREFERENCES.write().clear();
    assert!(result.is_ok());
    assert!(cache().lock().pending.contains_key(&33));
    assert_eq!(
        wm.lock().monitors()[0].workspaces()[1].name.as_deref(),
        Some("incoming")
    );
    assert_eq!(
        cache().lock().entries["PANEL-PATH-A"].monitor.workspaces()[1]
            .name
            .as_deref(),
        Some("outgoing")
    );
    assert_eq!(
        wm.lock().monitors()[1].workspaces()[0].layout_retiles,
        peer_retiles + 1
    );
    connect(
        &wm,
        vec![
            device(11, "PANEL-PATH-A", Some("Maker:Portrait:007")),
            device(22, "PANEL-PATH-B", None),
        ],
    );
    assert_eq!(
        wm.lock().monitors()[0].workspaces()[1].name.as_deref(),
        Some("outgoing")
    );
    assert_eq!(
        cache().lock().entries["returning"].monitor.workspaces()[1]
            .name
            .as_deref(),
        Some("incoming")
    );
    *cache().lock() = MonitorCache::default();
}

#[test]
fn ownership_ambiguity_duplicate_logical_monitor_is_non_destructive_without_scopes() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    {
        let mut manager = wm.lock();
        named_slot(&mut manager.monitors_mut()[0], "live-without-config");
        manager.monitors_mut()[0].workspaces_mut()[1]
            .floating_windows_mut()
            .push_back(Window { hwnd: 71 });
        manager.known_hwnds.insert(71, (0, 1));
    }
    let original = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    let alias = device(11, "other-target", Some("alias-target"));
    let peer = device(22, "PANEL-PATH-B", None);
    for rows in [[original.clone(), alias.clone()], [alias, original]] {
        connect(&wm, Vec::from_iter(rows.into_iter().chain([peer.clone()])));
        let manager = wm.lock();
        assert_eq!(manager.monitors().len(), 2);
        let monitor = &manager.monitors()[0];
        assert_eq!(
            monitor.workspaces().len(),
            2,
            "unchanged HMONITOR lost its live ring"
        );
        assert_eq!(monitor.device_id, "PANEL-PATH-A");
        assert_eq!(
            monitor.serial_number_id.as_deref(),
            Some("Maker:Portrait:007")
        );
        assert_eq!(monitor.focused_workspace_idx(), 1);
        assert_eq!(
            monitor.workspaces()[1].name.as_deref(),
            Some("live-without-config")
        );
        assert_eq!(monitor.workspaces()[1].floating_windows()[0].hwnd, 71);
        assert_eq!(manager.known_hwnds.get(&71), Some(&(0, 1)));
        assert!(cache().lock().entries.is_empty());
    }
}

#[test]
fn ownership_ambiguity_repeated_serial_aliases_do_not_prevent_a_later_scoped_renewal() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    let serial = "Maker:Portrait:007";
    let original = device(11, "PANEL-PATH-A", Some(serial));
    let alias = device(11, "other-target", Some(serial));
    let peer = device(22, "PANEL-PATH-B", None);
    let config = parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"));
    named_slot(&mut wm.lock().monitors_mut()[0], "renewal-ring");
    connect(&wm, vec![alias.clone(), original.clone(), peer.clone()]);
    load_fixture(&wm, &config).unwrap();
    connect(&wm, vec![original, alias, peer.clone()]);
    {
        let manager = wm.lock();
        let m = &manager.monitors()[0];
        assert_eq!(
            m.display_layout_default, None,
            "ambiguous raw rows granted a scope"
        );
        assert_eq!(
            m.workspaces().len(),
            2,
            "the scope wasn't applied, but the ring was lost"
        );
    }
    connect(&wm, vec![device(33, "new-port", Some(serial)), peer]);
    let manager = wm.lock();
    let m = &manager.monitors()[0];
    assert_eq!(m.id, 33);
    assert_eq!(m.workspaces()[1].name.as_deref(), Some("renewal-ring"));
    assert_eq!(m.display_layout_default, Some(DefaultLayout::Rows));
    assert!(cache().lock().entries.is_empty());
}

#[test]
fn ownership_ambiguity_target_alias_does_not_poison_another_displays_serial() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    let a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    let peer = device(22, "PANEL-PATH-B", Some("peer-renewal-serial"));
    connect(&wm, vec![a.clone(), peer.clone()]);
    named_slot(&mut wm.lock().monitors_mut()[1], "renewing-peer");
    let alias = device(11, "other-target", Some("peer-renewal-serial"));
    connect(&wm, vec![alias, a.clone(), peer.clone()]);
    load_fixture(
        &wm,
        &parse(&format!(
            "{BASE_LAYOUTS}\naether:display_layout:serial:peer-renewal-serial = scrolling"
        )),
    )
    .unwrap();
    assert_eq!(wm.lock().monitors()[1].display_layout_default, None);
    connect(&wm, vec![a, peer]);
    let manager = wm.lock();
    let peer = &manager.monitors()[1];
    assert_eq!(peer.workspaces()[1].name.as_deref(), Some("renewing-peer"));
    assert_eq!(peer.display_layout_default, Some(DefaultLayout::Scrolling));
}

#[test]
fn ownership_ambiguity_weak_live_path_does_not_choose_over_prior_cache() {
    let wm = physical_displays();
    let config = parse(&format!(
        "{BASE_LAYOUTS}{ROWS_ON_A}\naether:display_layout:device:PANEL-PATH-B = scrolling"
    ));
    load_fixture(&wm, &config).unwrap();
    {
        let mut manager = wm.lock();
        let live = &mut manager.monitors_mut()[0];
        named_slot(live, "incumbent");
        live.size.right = 710;
        live.workspaces_mut()[0].resize_dimensions = vec![Some(Rect {
            right: 714,
            ..Default::default()
        })];
        live.workspaces_mut()[1].set_explicit_layout(Layout::Default(DefaultLayout::VerticalStack));
        let peer = &mut manager.monitors_mut()[1];
        named_slot(peer, "peer");
        manager.focus_monitor(1).unwrap();
    }
    let returning = cached_owner(
        44,
        "PANEL-PATH-A",
        Some("returning-serial"),
        "cached-competitor",
    );
    // The cache key is deliberately unrelated to the observed device path.
    cache().lock().entries = [("preference".into(), returning)].into_iter().collect();
    FOCUS_LOADS.lock().clear();
    let peer = device(22, "PANEL-PATH-B", None);
    let mut weak = device(11, "PANEL-PATH-A", None);
    weak.size.right = 777;
    connect(&wm, vec![weak.clone(), peer.clone()]);
    {
        let manager = wm.lock();
        let live = &manager.monitors()[0];
        assert_eq!(
            live.size.right, 710,
            "weak path published geometry as if it proved the live physical owner"
        );
        assert_eq!(live.serial_number_id.as_deref(), Some("Maker:Portrait:007"));
        assert_eq!(live.workspaces()[1].name.as_deref(), Some("incumbent"));
        assert_eq!(
            live.workspaces()[0].layout_source,
            display_layout::WorkspaceLayoutSource::DisplayDefault {
                fallback: Layout::Default(DefaultLayout::BSP)
            }
        );
        assert_eq!(
            live.workspaces()[0].resize_dimensions[0].unwrap().right,
            714
        );
        assert_eq!(
            live.workspaces()[1].layout_source,
            display_layout::WorkspaceLayoutSource::Explicit
        );
        let peer = &manager.monitors()[manager.focused_monitor_idx()];
        assert_eq!(peer.id, 22);
        assert_eq!(peer.workspaces()[1].name.as_deref(), Some("peer"));
        assert_eq!(peer.display_layout_default, Some(DefaultLayout::Scrolling));
        assert!(FOCUS_LOADS.lock().is_empty());
        assert_eq!(cache().lock().entries.len(), 1);
    }
    weak.hmonitor = 33;
    *OBSERVED.lock() = vec![weak.clone(), peer.clone()];
    assert_eq!(
        wm.lock().monitor_idx_from_window(Window { hwnd: 33 }),
        None,
        "a stale-handle fallback treated the same ambiguous path as physical custody"
    );
    connect(&wm, vec![weak, peer.clone()]);
    assert_eq!(
        wm.lock().monitors()[0].id,
        11,
        "weak evidence rebound the live ring"
    );
    load_fixture(&wm, &parse(&format!(
        "{BASE_LAYOUTS}\naether:display_layout:device:PANEL-PATH-A = scrolling\naether:display_layout:device:PANEL-PATH-B = scrolling"
    ))).unwrap();
    assert_eq!(
        wm.lock().monitors()[0].display_layout_default,
        None,
        "reload revokes the previous rule without granting its replacement on held evidence"
    );

    // Positive readoption after uncertainty, then a verified real disconnect.
    connect(
        &wm,
        vec![
            device(33, "PANEL-PATH-A", Some("returning-serial")),
            peer.clone(),
        ],
    );
    {
        let manager = wm.lock();
        assert_eq!(
            manager.monitors()[0].workspaces()[1].name.as_deref(),
            Some("cached-competitor")
        );
        assert_eq!(
            manager.monitors()[0].display_layout_default,
            Some(DefaultLayout::Scrolling)
        );
        assert_eq!(
            manager.monitors()[1].workspaces()[1].name.as_deref(),
            Some("peer")
        );
        let cache = &cache().lock().entries;
        assert!(!cache.contains_key("preference"));
        assert_eq!(
            cache["Maker:Portrait:007"].monitor.workspaces()[1]
                .name
                .as_deref(),
            Some("incumbent")
        );
    }
    connect(&wm, vec![peer.clone()]);
    assert_eq!(wm.lock().monitors().len(), 1);
    assert_eq!(wm.lock().monitors()[0].id, 22);
    assert_eq!(
        cache().lock().entries["returning-serial"]
            .monitor
            .workspaces()[1]
            .name
            .as_deref(),
        Some("cached-competitor")
    );
    connect(
        &wm,
        vec![peer, device(34, "another-port", Some("returning-serial"))],
    );
    let manager = wm.lock();
    let returned = manager.monitors().iter().find(|m| m.id == 34).unwrap();
    assert_eq!(
        returned.workspaces()[1].name.as_deref(),
        Some("cached-competitor")
    );
    assert!(!cache().lock().entries.contains_key("returning-serial"));
    *cache().lock() = MonitorCache::default();
}

#[test]
fn ownership_equal_count_replacement_never_takes_old_ring_or_updates_peer() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    let config = parse(&format!(
        "{BASE_LAYOUTS}{ROWS_ON_A}\naether:display_layout:serial:synthetic-new = scrolling"
    ));
    load_fixture(&wm, &config).unwrap();
    let (peer_updates, peer_retiles) = {
        let mut manager = wm.lock();
        named_slot(&mut manager.monitors_mut()[0], "retired-owner");
        manager.monitors_mut()[0].workspaces_mut()[1]
            .floating_windows_mut()
            .push_back(Window { hwnd: 71 });
        manager.known_hwnds.insert(71, (0, 1));
        manager.known_hwnds.insert(72, (1, 1));
        let peer = &mut manager.monitors_mut()[1];
        named_slot(peer, "peer-owner");
        let work = &mut peer.workspaces_mut()[1];
        work.floating_windows_mut().push_back(Window { hwnd: 72 });
        work.set_explicit_layout(Layout::Default(DefaultLayout::VerticalStack));
        work.resize_dimensions = vec![Some(Rect {
            right: 73,
            ..Default::default()
        })];
        let counts = (work.topology_updates, work.layout_retiles);
        manager.focus_monitor(1).unwrap();
        counts
    };
    connect(
        &wm,
        vec![
            device(11, "PANEL-PATH-A", Some("synthetic-new")),
            device(22, "PANEL-PATH-B", None),
        ],
    );
    let manager = wm.lock();
    assert_eq!(manager.monitors().len(), 2);
    let new = manager.monitors().iter().find(|m| m.id == 11).unwrap();
    assert_eq!(
        new.workspaces().len(),
        1,
        "replacement received the retired ring"
    );
    assert_eq!(
        new.workspaces()[0].layout,
        Layout::Default(DefaultLayout::Scrolling)
    );
    let peer = &manager.monitors()[manager.focused_monitor_idx()];
    assert_eq!(peer.id, 22);
    assert_eq!(peer.focused_workspace_idx(), 1);
    assert_eq!(peer.workspaces()[1].name.as_deref(), Some("peer-owner"));
    assert_eq!(
        peer.workspaces()[1].layout,
        Layout::Default(DefaultLayout::VerticalStack)
    );
    assert_eq!(peer.workspaces()[1].resize_dimensions[0].unwrap().right, 73);
    assert_eq!(peer.workspaces()[1].floating_windows()[0].hwnd, 72);
    assert_eq!(manager.known_hwnds, [(72, (1, 1))].into_iter().collect());
    assert_eq!(
        (
            peer.workspaces()[1].topology_updates,
            peer.workspaces()[1].layout_retiles
        ),
        (peer_updates, peer_retiles)
    );
    assert!(cache().lock().entries.values().any(|e| {
        e.monitor
            .workspaces()
            .get(1)
            .and_then(|workspace| workspace.name.as_deref())
            == Some("retired-owner")
    }));
    *cache().lock() = MonitorCache::default();
}

#[test]
fn ownership_same_physical_serial_keeps_ring_across_device_path_change() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    named_slot(&mut wm.lock().monitors_mut()[0], "retained");
    connect(
        &wm,
        vec![
            device(33, "other-port", Some("Maker:Portrait:007")),
            device(22, "PANEL-PATH-B", None),
        ],
    );
    let manager = wm.lock();
    let target = &manager.monitors()[0];
    assert_eq!(target.id, 33);
    assert_eq!(target.device_id, "other-port");
    assert_eq!(target.workspaces()[1].name.as_deref(), Some("retained"));
    assert_eq!(
        target.workspaces()[1].layout,
        Layout::Default(DefaultLayout::Rows)
    );
    assert_eq!(target.focused_workspace_idx(), 1);
    assert_eq!(manager.monitors()[1].id, 22);
    assert!(cache().lock().entries.is_empty());
}

#[test]
fn ownership_verified_detach_rechecks_identity_even_when_counts_recover() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    named_slot(&mut wm.lock().monitors_mut()[0], "old-ring");
    let peer_updates = wm.lock().monitors()[1].workspaces()[0].topology_updates;
    let peer = device(22, "PANEL-PATH-B", None);
    connect_after_probe(
        &wm,
        Some(vec![peer.clone()]),
        vec![
            device(33, "PANEL-PATH-A", Some("replacement-after-detach")),
            peer,
        ],
    );
    let manager = wm.lock();
    assert_eq!(manager.monitors()[0].id, 33);
    assert_eq!(
        manager.monitors()[0].workspaces().len(),
        1,
        "recovered count is not recovered ownership"
    );
    assert_eq!(manager.monitors()[1].id, 22);
    assert_eq!(
        manager.monitors()[1].workspaces()[0].topology_updates,
        peer_updates
    );
    *cache().lock() = MonitorCache::default();
}

#[test]
fn ownership_missing_serial_does_not_erase_a_known_owner_before_replacement() {
    for weak_serial in [None, Some("UNKNOWN")] {
        *cache().lock() = MonitorCache::default();
        let wm = physical_displays();
        load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
        named_slot(&mut wm.lock().monitors_mut()[0], "known-owner");
        let peer = device(22, "PANEL-PATH-B", None);
        connect(
            &wm,
            vec![device(11, "PANEL-PATH-A", weak_serial), peer.clone()],
        );
        assert_eq!(
            wm.lock().monitors()[0].workspaces()[1].name.as_deref(),
            Some("known-owner")
        );
        connect(
            &wm,
            vec![device(33, "PANEL-PATH-A", Some("new-owner")), peer],
        );
        assert_eq!(wm.lock().monitors()[0].workspaces().len(), 1);
        *cache().lock() = MonitorCache::default();
    }
}

fn detached(monitor: Monitor) -> CachedMonitor {
    CachedMonitor {
        monitor,
        detached: Some(HashMap::new()),
    }
}
fn cached_owner(id: isize, path: &str, serial: Option<&str>, name: &str) -> CachedMonitor {
    let mut owner = Monitor {
        id,
        device_id: path.into(),
        serial_number_id: serial.map(str::to_owned),
        ..Default::default()
    };
    named_slot(&mut owner, name);
    detached(owner)
}
fn adopt_from_cache(serial: Option<&str>, entries: Vec<(&str, CachedMonitor)>) -> Option<String> {
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    cache().lock().entries = entries
        .into_iter()
        .map(|(key, owner)| (key.into(), owner))
        .collect();
    connect(
        &wm,
        vec![
            device(11, "PANEL-PATH-A", Some("Maker:Portrait:007")),
            device(22, "PANEL-PATH-B", None),
            device(33, "new-port", serial),
        ],
    );
    let out = wm
        .lock()
        .monitors()
        .iter()
        .find(|m| m.id == 33)
        .unwrap()
        .workspaces()
        .get(1)
        .and_then(|w| w.name.clone());
    *cache().lock() = MonitorCache::default();
    out
}
#[test]
fn ownership_cache_exact_serial_beats_a_proven_foreign_device_hit() {
    let foreign = cached_owner(44, "new-port", Some("foreign"), "foreign-ring");
    let exact = cached_owner(55, "old-port", Some("expected"), "exact-ring");
    assert_eq!(
        adopt_from_cache(
            Some("expected"),
            vec![("new-port", foreign), ("expected", exact)]
        )
        .as_deref(),
        Some("exact-ring")
    );
}
#[test]
fn ownership_cache_refuses_two_plausible_rings_and_requires_positive_no_serial_evidence() {
    let exact = cached_owner(55, "old-port", Some("expected"), "serial-ring");
    let device_only = cached_owner(44, "new-port", None, "device-ring");
    assert_eq!(
        adopt_from_cache(None, vec![("new-port", device_only.clone())]).as_deref(),
        Some("device-ring")
    );
    assert_eq!(
        adopt_from_cache(None, vec![("new-port", exact.clone())]),
        None,
        "cache key and absent serials are not evidence"
    );
    assert_eq!(
        adopt_from_cache(
            Some("expected"),
            vec![("new-port", device_only), ("expected", exact)]
        ),
        None,
        "two plausible rings: exact serial cannot prove the other ring is foreign"
    );
    let first = cached_owner(44, "new-port", Some("older"), "one");
    let second = cached_owner(55, "new-port", Some("later"), "another");
    assert_eq!(
        adopt_from_cache(None, vec![("new-port", first), ("later", second)]),
        None,
        "no serial: two cached incarnations of the same path"
    );
}

#[test]
fn ownership_swap_rebinds_inherited_slots_even_before_unchanged_reload() {
    let wm = physical_displays();
    let config = parse(&format!(
        "{BASE_LAYOUTS}{ROWS_ON_A}\naether:display_layout:device:PANEL-PATH-B = scrolling"
    ));
    load_fixture(&wm, &config).unwrap();
    let check = |manager: &WindowManager| {
        let a = &manager.monitors()[0];
        let b = &manager.monitors()[1];
        assert_eq!(a.workspaces()[1].name.as_deref(), Some("from-b"));
        assert_eq!(b.workspaces()[1].name.as_deref(), Some("from-a"));
        assert_eq!(
            a.workspaces()[0].layout,
            Layout::Default(DefaultLayout::Rows)
        );
        assert_eq!(
            b.workspaces()[0].layout,
            Layout::Default(DefaultLayout::Scrolling)
        );
        assert_eq!(
            a.workspaces()[1].layout,
            Layout::Default(DefaultLayout::BSP)
        );
        assert_eq!(
            b.workspaces()[1].layout,
            Layout::Default(DefaultLayout::VerticalStack)
        );
    };
    {
        let mut manager = wm.lock();
        named_slot(&mut manager.monitors_mut()[0], "from-a");
        named_slot(&mut manager.monitors_mut()[1], "from-b");
        manager.monitors_mut()[0].workspaces_mut()[1]
            .set_explicit_layout(Layout::Default(DefaultLayout::VerticalStack));
        manager.monitors_mut()[1].workspaces_mut()[1]
            .set_explicit_layout(Layout::Default(DefaultLayout::BSP));
        manager.swap_monitor_workspaces(0, 1).unwrap();
        check(&manager);
    }
    load_fixture(&wm, &config).unwrap();
    check(&wm.lock());
}

#[test]
fn ownership_unclosed_scoped_block_rejects_at_reload_without_partial_publication() {
    let wm = physical_displays();
    let initial = parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"));
    load_fixture(&wm, &initial).unwrap();
    *config_ipc::WM.lock() = Some(wm.clone());
    let publications = PUBLICATIONS.load(Ordering::SeqCst);
    let rules = RULE_WRITES.load(Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("aether-scope-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    std::fs::write(
        path.join("inc.conf"),
        "device:PANEL-PATH-B = scrolling\n}\n",
    )
    .unwrap();
    std::fs::write(
        path.join("root.conf"),
        "general:layout = scrolling\naether {\ndisplay_layout {\nsource = inc.conf\n",
    )
    .unwrap();
    let incomplete = HyprConf::load(&path.join("root.conf"));
    std::fs::write(
        path.join("root.conf"),
        "aether {\ndisplay_layout {\nsource = inc.conf\n}\n",
    )
    .unwrap();
    let balanced = HyprConf::load(&path.join("root.conf"));
    std::fs::remove_dir_all(&path).unwrap();
    for invalid in [
        incomplete,
        parse("aether {\ndisplay_layout {\ndevice:PANEL-PATH-B = scrolling"),
        parse("aether:display_layout {"),
    ] {
        *RELOAD_CONFIG_INPUT.lock() = Some(invalid);
        assert!(
            config_ipc::request("reload", "").starts_with("error:"),
            "incomplete scope was published"
        );
        assert_eq!(PUBLICATIONS.load(Ordering::SeqCst), publications);
        assert_eq!(RULE_WRITES.load(Ordering::SeqCst), rules);
        assert_eq!(
            accepted_option("general:layout").as_deref(),
            Some("dwindle")
        );
        assert_eq!(
            wm.lock().monitors()[0].workspaces()[0].layout,
            Layout::Default(DefaultLayout::Rows)
        );
    }
    load_fixture(&wm, &balanced).unwrap();
    assert_eq!(
        wm.lock().monitors()[1].workspaces()[0].layout,
        Layout::Default(DefaultLayout::Scrolling)
    );
    load_fixture(
        &wm,
        &parse(&format!(
            "{BASE_LAYOUTS}{ROWS_ON_A}\ngeneral {{\ngaps_in = 13"
        )),
    )
    .unwrap();
    assert_eq!(accepted_option("general:gaps_in").as_deref(), Some("13"));
}

#[test]
fn ownership_threshold_exit_recovers_manual_and_inherited_base_after_reload_and_cache() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    let config = parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"));
    load_fixture(&wm, &config).unwrap();
    let over = Layout::Default(DefaultLayout::Scrolling);
    let container = |slot| Container {
        windows: Ring {
            entries: [Window { hwnd: 80 + slot }].into(),
            focused: 0,
        },
        ..Default::default()
    };
    let verify = |monitor: &mut Monitor, active: bool| {
        for (slot, base) in [(0, DefaultLayout::VerticalStack), (1, DefaultLayout::Rows)] {
            let work = &mut monitor.workspaces_mut()[slot];
            work.apply_layout_rules();
            assert_eq!(
                work.layout,
                if active { over } else { Layout::Default(base) },
                "threshold corrupted slot {slot}"
            );
        }
    };
    {
        let mut manager = wm.lock();
        manager
            .set_workspace_layout_default(0, 0, DefaultLayout::VerticalStack)
            .unwrap();
        let target = &mut manager.monitors_mut()[0];
        named_slot(target, "inherited");
        for (slot, work) in target.workspaces_mut().iter_mut().enumerate() {
            work.layout_rules = vec![(1, over)];
            work.add_container_to_back(container(slot as isize));
        }
        verify(target, true);
        for work in target.workspaces_mut() {
            work.containers_mut().pop_back();
        }
        verify(target, false);
        for (slot, work) in target.workspaces_mut().iter_mut().enumerate() {
            work.add_container_to_back(container(slot as isize));
        }
        verify(target, true);
    }
    load_fixture(&wm, &config).unwrap();
    verify(&mut wm.lock().monitors_mut()[0], true);
    let peer = device(22, "PANEL-PATH-B", None);
    connect(&wm, vec![peer.clone()]);
    connect(
        &wm,
        vec![
            peer,
            device(33, "synthetic-return-port", Some("Maker:Portrait:007")),
        ],
    );
    let mut manager = wm.lock();
    let readopted = manager
        .monitors_mut()
        .iter_mut()
        .find(|monitor| monitor.id == 33)
        .unwrap();
    assert_eq!(readopted.workspaces()[1].name.as_deref(), Some("inherited"));
    verify(readopted, true);
    for work in readopted.workspaces_mut() {
        work.containers_mut().pop_back();
    }
    verify(readopted, false);
    *cache().lock() = MonitorCache::default();
}

#[test]
fn ownership_state_restore_keeps_destination_layout_policy_without_changing_legacy_restore() {
    let wm = physical_displays();
    let config = parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"));
    load_fixture(&wm, &config).unwrap();
    let snapshot = || {
        let mut snapshot = fixture().monitors;
        for monitor in snapshot.elements_mut() {
            monitor.ensure_workspace_count(2);
            for (slot, work) in monitor.workspaces_mut().iter_mut().enumerate() {
                work.name = Some(format!("restored-{slot}"));
                work.layout = Layout::Default(DefaultLayout::Scrolling);
            }
        }
        State { monitors: snapshot }
    };
    {
        let mut manager = wm.lock();
        manager
            .set_workspace_layout_default(0, 0, DefaultLayout::VerticalStack)
            .unwrap();
        manager.monitors_mut()[1].ensure_workspace_count(2);
        manager
            .set_workspace_layout_default(1, 1, DefaultLayout::Rows)
            .unwrap();
        let policy = &mut manager.monitors_mut()[0].workspaces_mut()[0];
        policy.layout_flip = Some(true);
        policy.layout_rules = vec![(5, Layout::Default(DefaultLayout::Rows))];
        policy.layout_options_rules = vec![(7, empty_layout_options())];
        policy
            .layout_defaults_cache
            .insert(DefaultLayout::Rows, empty_layout_options());
        manager.apply_state(snapshot());
        assert_eq!(
            manager.monitors()[0].workspaces()[0].layout,
            Layout::Default(DefaultLayout::VerticalStack)
        );
        assert_eq!(
            manager.monitors()[0].workspaces()[1].layout,
            Layout::Default(DefaultLayout::Rows)
        );
        assert_eq!(
            manager.monitors()[1].workspaces()[0].layout,
            Layout::Default(DefaultLayout::Scrolling),
            "unrelated inherited destination lost saved layout"
        );
        assert_eq!(
            manager.monitors()[1].workspaces()[1].layout,
            Layout::Default(DefaultLayout::Rows)
        );
        let policy = &manager.monitors()[0].workspaces()[0];
        assert_eq!(policy.layout_flip, Some(true));
        assert_eq!(
            policy.layout_rules,
            vec![(5, Layout::Default(DefaultLayout::Rows))]
        );
        assert_eq!(
            policy.layout_options_rules,
            vec![(7, empty_layout_options())]
        );
        assert!(
            policy
                .layout_defaults_cache
                .contains_key(&DefaultLayout::Rows)
        );
        assert_eq!(
            manager.monitors()[1].workspaces()[1].name.as_deref(),
            Some("restored-1")
        );
    }
    load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
    let mut manager = wm.lock();
    manager.apply_state(snapshot());
    assert_eq!(
        manager.monitors()[0].workspaces()[0].layout,
        Layout::Default(DefaultLayout::VerticalStack)
    );
    assert_eq!(
        manager.monitors()[1].workspaces()[0].layout,
        Layout::Default(DefaultLayout::Scrolling)
    );
}

#[test]
fn ownership_global_only_keeps_legacy_threshold_behavior_and_later_scope_recovers_base() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
    {
        let mut manager = wm.lock();
        manager
            .set_workspace_layout_default(0, 0, DefaultLayout::VerticalStack)
            .unwrap();
        let work = &mut manager.monitors_mut()[0].workspaces_mut()[0];
        work.layout_rules = vec![(1, Layout::Default(DefaultLayout::Scrolling))];
        work.add_container_to_back(Container::default());
        work.apply_layout_rules();
        work.containers_mut().pop_back();
        work.apply_layout_rules();
        assert_eq!(work.layout, Layout::Default(DefaultLayout::Scrolling));
    }
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    assert_eq!(
        wm.lock().monitors()[0].workspaces()[0].layout,
        Layout::Default(DefaultLayout::VerticalStack)
    );
}

#[test]
fn ownership_count_neutral_readopts_only_the_returning_ring_without_activating_the_peer() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    {
        let mut manager = wm.lock();
        named_slot(&mut manager.monitors_mut()[0], "newly-retired-ring");
        manager.focus_monitor(1).unwrap();
    }
    let returned = cached_owner(
        44,
        "PANEL-PATH-A",
        Some("returning-serial"),
        "returning-ring",
    );
    cache().lock().entries = [("PANEL-PATH-A".into(), returned)].into_iter().collect();
    DISPLAY_INDEX_PREFERENCES
        .write()
        .insert(0, "PANEL-PATH-A".into());
    FOCUS_LOADS.lock().clear();
    connect(
        &wm,
        vec![
            device(33, "PANEL-PATH-A", Some("returning-serial")),
            device(22, "PANEL-PATH-B", None),
        ],
    );
    let manager = wm.lock();
    assert_eq!(
        manager.monitors()[0].workspaces()[1].name.as_deref(),
        Some("returning-ring")
    );
    assert_eq!(manager.monitors()[manager.focused_monitor_idx()].id, 22);
    assert_eq!(&*FOCUS_LOADS.lock(), &[(33, false)]);
    assert_eq!(
        cache()
            .lock()
            .entries
            .get("PANEL-PATH-A")
            .unwrap()
            .monitor
            .workspaces()[1]
            .name
            .as_deref(),
        Some("newly-retired-ring")
    );
    DISPLAY_INDEX_PREFERENCES.write().clear();
    *cache().lock() = MonitorCache::default();
}

#[test]
fn ownership_unknown_serial_cache_readoption_still_fences_a_later_known_replacement() {
    let wm = physical_displays();
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    cache().lock().entries = [(
        "expected".into(),
        cached_owner(44, "new-port", Some("expected"), "known-cached-ring"),
    )]
    .into_iter()
    .collect();
    let a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    let peer = device(22, "PANEL-PATH-B", None);
    connect(
        &wm,
        vec![a.clone(), peer.clone(), device(33, "new-port", None)],
    );
    assert_eq!(
        wm.lock().monitors()[2]
            .workspaces()
            .get(1)
            .and_then(|ws| ws.name.as_deref()),
        Some("known-cached-ring"),
        "unique device path should admit the cached ring without an observed serial"
    );
    connect(
        &wm,
        vec![a, peer, device(34, "new-port", Some("different-owner"))],
    );
    assert_eq!(wm.lock().monitors()[2].workspaces().len(), 1);
    *cache().lock() = MonitorCache::default();
}

#[test]
fn ownership_stale_window_handle_lookup_cannot_publish_a_replacement_identity() {
    let wm = physical_displays();
    let mut manager = wm.lock();
    let peer = device(22, "PANEL-PATH-B", None);
    *OBSERVED.lock() = vec![device(33, "PANEL-PATH-A", Some("foreign")), peer.clone()];
    assert_eq!(manager.monitor_idx_from_window(Window { hwnd: 33 }), None);
    assert_eq!(manager.monitors()[0].id, 11);
    *OBSERVED.lock() = vec![
        device(33, "synthetic-other-port", Some("Maker:Portrait:007")),
        peer,
    ];
    assert_eq!(
        manager.monitor_idx_from_window(Window { hwnd: 33 }),
        Some(0)
    );
    assert_eq!(
        manager.monitors()[0].id,
        11,
        "routing must not publish the observation"
    );
}

#[test]
fn ownership_swap_installs_both_destinations_before_a_failing_native_load() {
    let wm = physical_displays();
    let config = parse(&format!(
        "{BASE_LAYOUTS}{ROWS_ON_A}\naether:display_layout:device:PANEL-PATH-B = scrolling"
    ));
    load_fixture(&wm, &config).unwrap();
    let mut manager = wm.lock();
    named_slot(&mut manager.monitors_mut()[0], "from-first");
    named_slot(&mut manager.monitors_mut()[1], "from-second");
    FAIL_FOCUS_LOAD_ON.store(11, Ordering::SeqCst);
    assert_eq!(
        manager.swap_monitor_workspaces(0, 1),
        Err("synthetic native load failure".into())
    );
    assert_eq!(
        manager.monitors()[1].workspaces()[1].name.as_deref(),
        Some("from-first")
    );
    assert_eq!(
        manager.monitors()[0].workspaces()[1].layout,
        Layout::Default(DefaultLayout::Rows)
    );
    assert_eq!(
        manager.monitors()[1].workspaces()[1].layout,
        Layout::Default(DefaultLayout::Scrolling)
    );
}

fn cached_members_container(handles: &[isize]) -> Container {
    let mut container = Container::default();
    container
        .windows_mut()
        .extend(handles.iter().map(|&hwnd| Window { hwnd }));
    container
}

fn multi_return(fail_first: bool) {
    let wm = physical_displays();
    *cache().lock() = MonitorCache::default();
    let original = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    let peer = device(22, "PANEL-PATH-B", None);
    let first = device(44, "RETURN-A", Some("returning-a"));
    let second = device(55, "RETURN-C", Some("returning-c"));
    connect(
        &wm,
        vec![
            original.clone(),
            peer.clone(),
            first.clone(),
            second.clone(),
        ],
    );
    {
        let mut manager = wm.lock();
        named_slot(&mut manager.monitors_mut()[0], "outgoing");
        named_slot(&mut manager.monitors_mut()[2], "first");
        named_slot(&mut manager.monitors_mut()[3], "second");
        let a = &mut manager.monitors_mut()[2].workspaces_mut()[1];
        a.workspace_config = Some(WorkspaceConfig {
            workspace_rules: Some(vec![()]),
            initial_workspace_rules: Some(vec![()]),
        });
        a.maximized_window = Some(Window { hwnd: 711 });
        let c = &mut manager.monitors_mut()[3].workspaces_mut()[1];
        c.workspace_config = Some(WorkspaceConfig {
            workspace_rules: Some(vec![()]),
            initial_workspace_rules: None,
        });
        c.add_container_to_back(cached_members_container(&[712]));
        c.add_container_to_back(cached_members_container(&[713]));
        c.add_container_to_back(cached_members_container(&[-719, 717]));
        c.floating_windows_mut().push_back(Window { hwnd: 714 });
        c.maximized_window = Some(Window { hwnd: 716 });
        c.monocle_container = Some(cached_members_container(&[715, 718]));
    }
    // C disconnects first. The same window is then managed by A before A
    // disconnects, so both legitimate captures remember it on return.
    connect(&wm, vec![original.clone(), peer.clone(), first.clone()]);
    wm.lock().monitors_mut()[2].workspaces_mut()[1]
        .floating_windows_mut()
        .push_back(Window { hwnd: 715 });
    connect(&wm, vec![original, peer.clone()]);
    {
        // While both are away, surviving/model-only and indexed owners override
        // their stale captures. A window may also have visited both cached rings.
        let mut manager = wm.lock();
        let p = &mut manager.monitors_mut()[1].workspaces_mut()[0];
        p.add_container_to_back(cached_members_container(&[712]));
        p.floating_windows_mut().push_back(Window { hwnd: 714 });
        p.maximized_window = Some(Window { hwnd: 716 });
        manager.known_hwnds.insert(712, (1, 0));
        manager.known_hwnds.insert(713, (1, 0)); // reserved without a visible member
    }
    WORKSPACE_MATCHING_RULES.lock().clear();
    let provider = || {
        vec![
            Ok(device(33, "RETURN-A", Some("returning-a"))),
            Ok(peer.clone()),
            Ok(device(66, "RETURN-C", Some("returning-c"))),
        ]
        .into_iter()
    };
    FOCUS_LOADS.lock().clear();
    RESTORES.lock().clear();
    PLACE_ATTEMPTS.lock().clear();
    if fail_first {
        FAIL_FOCUS_LOAD_ON.store(33, Ordering::SeqCst);
        reconcile_fixture(&wm, provider).unwrap();
        assert!(cache().lock().pending.contains_key(&33));
        assert_eq!(&*FOCUS_LOADS.lock(), &[(33, true), (66, true)]);
    } else {
        reconcile_fixture(&wm, provider).unwrap();
        assert_eq!(&*FOCUS_LOADS.lock(), &[(33, true), (66, true)]);
    }
    let restored = RESTORES.lock().clone();
    assert!(restored.contains(&717) && restored.contains(&711));
    assert!(
        PLACE_ATTEMPTS.lock().contains(&66),
        "the second return was never placed"
    );
    if fail_first {
        assert!(
            !PLACE_ATTEMPTS.lock().contains(&33),
            "placement ran before load"
        );
    }
    for replay in [false, true] {
        if replay {
            PLACE_ATTEMPTS.lock().clear();
            reconcile_fixture(&wm, provider).unwrap();
            if fail_first {
                assert_eq!(&*FOCUS_LOADS.lock(), &[(33, true), (66, true), (33, false)]);
                assert_eq!(&*PLACE_ATTEMPTS.lock(), &[33]);
            } else {
                assert_eq!(&*FOCUS_LOADS.lock(), &[(33, true), (66, true)]);
                assert!(PLACE_ATTEMPTS.lock().is_empty());
            }
            assert!(cache().lock().pending.is_empty());
            assert_eq!(&*RESTORES.lock(), &restored);
        }
        let rules = WORKSPACE_MATCHING_RULES.lock();
        let owners: Vec<_> = rules
            .iter()
            .map(|r| (r.monitor_index, r.workspace_index, r.initial_only))
            .collect();
        let ids: Vec<_> = wm.lock().monitors().iter().map(|m| m.id).collect();
        let owners: Vec<_> = owners
            .iter()
            .map(|&(i, j, initial)| (ids[i], j, initial))
            .collect();
        assert_eq!(owners, [(33, 1, false), (33, 1, true), (66, 1, false)]);
        drop(rules);
        let manager = wm.lock();
        let members = |hwnd| {
            manager
                .monitors()
                .iter()
                .flat_map(|m| {
                    m.workspaces().iter().flat_map(move |w| {
                        w.member_windows()
                            .filter(move |win| win.hwnd == hwnd)
                            .map(move |_| m.id)
                    })
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(members(712), [22]);
        assert!(members(713).is_empty());
        assert!(manager.known_hwnds.contains_key(&713));
        assert_eq!(members(714), [22]);
        assert_eq!(members(715), [33]);
        assert_eq!(members(716), [22]);
        assert!(members(-719).is_empty());
        for (hwnd, owner) in [(711, 33), (717, 66), (718, 66)] {
            assert_eq!(members(hwnd), [owner]);
        }
        for (handle, name) in [(33, "first"), (66, "second")] {
            let m = manager.monitors().iter().find(|m| m.id == handle).unwrap();
            assert_eq!(
                m.workspaces()[m.focused_workspace_idx()].name.as_deref(),
                Some(name)
            );
        }
        let entries = &cache().lock().entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries["Maker:Portrait:007"].monitor.workspaces()[1]
                .name
                .as_deref(),
            Some("outgoing")
        );
    }
    *cache().lock() = MonitorCache::default();
}
#[test]
fn ownership_multi_return_native_failure_and_repeat() {
    multi_return(true);
}
#[test]
fn ownership_multi_return_success_and_repeat() {
    multi_return(false);
}

fn startup_with_shared_serial(partial: bool) -> Arc<Mutex<WindowManager>> {
    let wm = physical_displays();
    let serial = Some("Maker:Portrait:007");
    *cache().lock() = MonitorCache::default();
    DUPLICATE_MONITOR_SERIAL_IDS.write().clear();
    *OBSERVED.lock() = vec![
        device(11, "PANEL-PATH-A", serial),
        device(22, "PANEL-PATH-B", serial),
    ];
    {
        let mut manager = wm.lock();
        manager.monitors_mut().clear();
        STARTUP_INCOMPLETE.store(partial, Ordering::SeqCst);
        WindowsApi::load_monitor_information(&mut manager).unwrap();
        assert_eq!(manager.monitors().len(), 2);
        assert_eq!(manager.display_layout_inventory.is_empty(), partial);
        assert_eq!(
            (
                &*manager.monitors()[0].device_id,
                &*manager.monitors()[1].device_id
            ),
            ("PANEL-PATH-A", "PANEL-PATH-B")
        );
        assert_eq!(DUPLICATE_MONITOR_SERIAL_IDS.read().is_empty(), partial);
        named_slot(&mut manager.monitors_mut()[0], "startup-a");
        named_slot(&mut manager.monitors_mut()[1], "startup-b");
    }
    load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
    wm
}
#[test]
fn ownership_partial_startup_then_complete_read_and_established_conflict() {
    let wm = startup_with_shared_serial(true);
    let serial = Some("Maker:Portrait:007");
    for _ in 0..2 {
        connect(
            &wm,
            vec![
                device(11, "PANEL-PATH-A", serial),
                device(22, "PANEL-PATH-B", None),
            ],
        );
        let manager = wm.lock();
        assert_eq!(
            manager.display_layout_inventory.len(),
            2,
            "a complete read must recover both rings"
        );
        let (a, b) = (&manager.monitors()[0], &manager.monitors()[1]);
        assert_eq!(
            (a.serial_number_id.as_deref(), b.serial_number_id.as_deref()),
            (serial, None)
        );
        assert_eq!(
            (a.display_layout_default, b.display_layout_default),
            (Some(DefaultLayout::Rows), None)
        );
        assert_eq!(
            (
                a.workspaces()[1].name.as_deref(),
                b.workspaces()[1].name.as_deref()
            ),
            (Some("startup-a"), Some("startup-b"))
        );
    }
    // Now A's serial *is* established. B's path and A's serial both claim B;
    // unlike the partial startup observation this genuinely ambiguous move must wait.
    for _ in 0..2 {
        connect(
            &wm,
            vec![
                device(11, "PANEL-PATH-A", None),
                device(22, "PANEL-PATH-B", serial),
            ],
        );
        let manager = wm.lock();
        assert!(manager.display_layout_inventory.is_empty());
        assert_eq!(manager.monitors()[0].serial_number_id.as_deref(), serial);
        assert_eq!(manager.monitors()[1].serial_number_id, None);
        assert!(cache().lock().entries.is_empty());
    }
}
#[test]
fn ownership_complete_startup_collision_is_not_provisional() {
    let wm = startup_with_shared_serial(false);
    for _ in 0..2 {
        connect(
            &wm,
            vec![
                device(11, "PANEL-PATH-A", Some("Maker:Portrait:007")),
                device(22, "PANEL-PATH-B", None),
            ],
        );
        let manager = wm.lock();
        assert_eq!(manager.display_layout_inventory.len(), 2);
        assert!(
            manager
                .monitors()
                .iter()
                .all(|m| m.serial_number_id.is_none() && m.display_layout_default.is_none())
        );
        assert_eq!(
            &*DUPLICATE_MONITOR_SERIAL_IDS.read(),
            &["Maker:Portrait:007"]
        );
    }
    DUPLICATE_MONITOR_SERIAL_IDS.write().clear();
}
#[test]
fn ownership_startup_preference_expires_without_proving_a_ring_or_a_scoped_layout() {
    let serial = Some("Maker:Portrait:007");
    for ambiguous_first in [false, true] {
        let wm = physical_displays();
        *cache().lock() = MonitorCache::default();
        DUPLICATE_MONITOR_SERIAL_IDS.write().clear();
        DISPLAY_INDEX_PREFERENCES
            .write()
            .insert(9, serial.unwrap().into());
        {
            let mut manager = wm.lock();
            manager.monitors_mut().clear();
            *OBSERVED.lock() = vec![
                device(11, "PANEL-PATH-A", None),
                device(22, "PANEL-PATH-B", serial),
            ];
            STARTUP_INCOMPLETE.store(true, Ordering::SeqCst);
            WindowsApi::load_monitor_information(&mut manager).unwrap();
            let b = manager.monitor_usr_idx_map[&9];
            assert_eq!(manager.monitors()[b].id, 22);
            assert!(
                manager
                    .monitors()
                    .iter()
                    .all(|m| m.serial_number_id.is_none())
            );
            named_slot(&mut manager.monitors_mut()[b], "B ring");
        }
        load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
        assert!(
            wm.lock()
                .monitors()
                .iter()
                .all(|m| m.display_layout_default.is_none())
        );
        // A different handle and different port cannot route on the hint.
        *OBSERVED.lock() = vec![
            device(11, "PANEL-PATH-A", None),
            device(33, "OTHER-PORT", serial),
        ];
        assert_eq!(wm.lock().monitor_idx_from_window(Window { hwnd: 33 }), None);
        if ambiguous_first {
            for _ in 0..2 {
                connect(
                    &wm,
                    vec![
                        device(11, "PANEL-PATH-A", None),
                        device(22, "PANEL-PATH-B", serial),
                        device(22, "ALIAS-PORT", None),
                    ],
                );
                let manager = wm.lock();
                assert!(manager.display_layout_inventory.is_empty());
                assert!(!manager.monitor_usr_idx_map.contains_key(&9));
                assert!(
                    manager
                        .monitors()
                        .iter()
                        .all(|m| m.startup_preference_serial.is_none())
                );
            }
        }
        // The complete sample gives the serial to A, not B. Rebuild the legacy
        // map and scope from it, retaining B's ring by its unique path only.
        for _ in 0..2 {
            connect(
                &wm,
                vec![
                    device(11, "PANEL-PATH-A", serial),
                    device(22, "PANEL-PATH-B", None),
                ],
            );
            let manager = wm.lock();
            assert_eq!(manager.display_layout_inventory.len(), 2);
            let a = &manager.monitors()[manager.monitor_usr_idx_map[&9]];
            assert_eq!(
                (
                    a.id,
                    a.serial_number_id.as_deref(),
                    a.display_layout_default
                ),
                (11, serial, Some(DefaultLayout::Rows))
            );
            let b = manager.monitors().iter().find(|m| m.id == 22).unwrap();
            assert_eq!(b.workspaces()[1].name.as_deref(), Some("B ring"));
            assert!(b.serial_number_id.is_none() && b.display_layout_default.is_none());
            assert!(
                manager
                    .monitors()
                    .iter()
                    .all(|m| m.startup_preference_serial.is_none())
            );
            assert!(cache().lock().entries.is_empty());
        }
        DISPLAY_INDEX_PREFERENCES.write().clear();
    }
}

#[test]
fn ownership_review_preference_copy_is_not_a_detached_owner() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    let a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    let b = device(22, "PANEL-PATH-B", None);
    let c = device(33, "THIRD-PORT", Some("third"));
    DISPLAY_INDEX_PREFERENCES
        .write()
        .insert(0, "PANEL-PATH-A".into());
    let original = wm.lock().monitors()[0].clone();
    insert_in_monitor_cache("Maker:Portrait:007", original);
    connect(&wm, vec![a.clone(), b.clone(), c.clone()]);
    assert_eq!(wm.lock().monitors().len(), 3);
    named_slot(&mut wm.lock().monitors_mut()[0], "newer than config copy");
    connect(&wm, vec![b.clone(), c.clone()]);
    connect(&wm, vec![a, b, c]);
    assert_eq!(
        wm.lock().monitors()[0].workspaces()[1].name.as_deref(),
        Some("newer than config copy")
    );
    DISPLAY_INDEX_PREFERENCES.write().clear();
    *cache().lock() = MonitorCache::default();
}
#[test]
fn ownership_review_empty_fences_and_accepted_no_slot_publication() {
    for verify in [false, true] {
        *cache().lock() = MonitorCache::default();
        let wm = physical_displays();
        let a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
        let mut b = device(22, "PANEL-PATH-B", None);
        load_fixture(&wm, &parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}"))).unwrap();
        let before = MONITOR_NOTICES.load(Ordering::SeqCst);
        connect_after_probe(&wm, verify.then(|| vec![b.clone()]), vec![]);
        assert!(wm.lock().display_layout_inventory.is_empty());
        assert_eq!(wm.lock().monitors().len(), 2);
        load_fixture(
            &wm,
            &parse(&format!(
                "{BASE_LAYOUTS}{}",
                ROWS_ON_A.replace("rows", "scrolling")
            )),
        )
        .unwrap();
        assert_eq!(
            wm.lock().monitors()[0].display_layout_default,
            None,
            "empty inventory cannot authorize the replacement after the old rule is revoked"
        );
        assert_eq!(MONITOR_NOTICES.load(Ordering::SeqCst), before);
        DELIVERED_AREAS.lock().clear();
        b.work_area_size.left = 91;
        connect(&wm, vec![a, b]);
        assert_eq!(wm.lock().monitors()[1].work_area_size.left, 91);
        assert_eq!(
            wm.lock().monitors()[0].display_layout_default,
            Some(DefaultLayout::Scrolling)
        );
        assert_eq!(MONITOR_NOTICES.load(Ordering::SeqCst), before + 1);
        assert!(
            DELIVERED_AREAS
                .lock()
                .iter()
                .any(|(id, r)| *id == 22 && r.left == 91)
        );
    }
}
#[test]
fn ownership_review_filter_preserves_selected_stack_and_member_and_rejects_reused_hwnds() {
    *cache().lock() = MonitorCache::default();
    let wm = physical_displays();
    let a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    let b = device(22, "PANEL-PATH-B", None);
    {
        let mut wm = wm.lock();
        let w = &mut wm.monitors_mut()[0].workspaces_mut()[0];
        for handles in [&[-1][..], &[-2, 21, 22], &[23]] {
            w.add_container_to_back(cached_members_container(handles));
        }
        w.focus_container(1);
        w.containers_mut()[1].focus_window(1);
        let mut monocle = cached_members_container(&[-3, 31, 32]);
        monocle.focus_window(1);
        w.monocle_container = Some(monocle);
        w.maximized_window = Some(Window { hwnd: 41 });
        w.floating_windows_mut()
            .extend([42, 43, 44].map(|hwnd| Window { hwnd }));
        HWND_OWNERS.lock().insert(44, (0, 0));
    }
    connect(&wm, vec![b.clone()]);
    HWND_OWNERS
        .lock()
        .extend([(41, (303, 2)), (42, (1, 303)), (44, (1, 2))]);
    RESTORES.lock().clear();
    connect(&wm, vec![a, b]);
    let wm = wm.lock();
    let w = &wm
        .monitors()
        .iter()
        .find(|m| m.id == 11)
        .unwrap()
        .workspaces()[0];
    assert_eq!(
        w.focused_container()
            .unwrap()
            .focused_window()
            .unwrap()
            .hwnd,
        21
    );
    assert_eq!(
        w.monocle_container
            .as_ref()
            .unwrap()
            .focused_window()
            .unwrap()
            .hwnd,
        31
    );
    assert!(w.maximized_window.is_none());
    assert_eq!(
        w.floating_windows()
            .iter()
            .map(|w| w.hwnd)
            .collect::<Vec<_>>(),
        [43]
    );
    assert_eq!(&*RESTORES.lock(), &[21, 23, 31, 43]);
    HWND_OWNERS.lock().clear();
}

#[test]
fn ownership_topology_and_scoped_retry_settle_one_placement() {
    for (fail_topology, retry_by_reload) in [(false, false), (true, false), (true, true)] {
        *cache().lock() = Default::default();
        let wm = physical_displays();
        load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
        wm.lock().monitors_mut()[0].workspaces_mut()[0].name = Some("owed".into());
        *RELOAD_CONFIG_INPUT.lock() = Some(parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}")));
        *FAIL_DISPLAY_PLACEMENT.lock() = Some("owed".into());
        assert!(reload(&wm).is_err());
        *FAIL_DISPLAY_PLACEMENT.lock() = None;
        DISPLAY_PLACEMENTS.lock().clear();
        PLACE_ATTEMPTS.lock().clear();
        let a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
        if fail_topology {
            FAIL_PLACE_ON.store(11, Ordering::SeqCst);
        }
        connect(&wm, vec![a.clone()]); // B departs: topology owns placement of A.
        assert_eq!(&*PLACE_ATTEMPTS.lock(), &[11]);
        assert!(DISPLAY_PLACEMENTS.lock().is_empty());
        if retry_by_reload {
            reload(&wm).unwrap();
        } else {
            connect(&wm, vec![a.clone()]);
        }
        connect(&wm, vec![a]);
        reload(&wm).unwrap();
        let native = PLACE_ATTEMPTS.lock().clone();
        let scoped = DISPLAY_PLACEMENTS.lock().clone();
        assert!(native.iter().all(|h| *h == 11));
        assert!(
            scoped
                .iter()
                .all(|p| *p == ("owed".into(), Layout::Default(DefaultLayout::Rows)))
        );
        assert_eq!(
            native.len() - usize::from(fail_topology) + scoped.len(),
            1,
            "topology fail={fail_topology}, retry by reload={retry_by_reload}: {native:?} / {scoped:?}"
        );
    }
}

#[test]
fn ownership_initial_enumeration_failure_withholds_new_selectors() {
    check_failed_enumeration(false);
}

#[test]
fn ownership_confirmation_withholds_new_selectors_during_reload_and_after_failure() {
    check_failed_enumeration(true);
}

fn check_failed_enumeration(verify: bool) {
    *cache().lock() = Default::default();
    let wm = physical_displays();
    let old = format!("{BASE_LAYOUTS}{ROWS_ON_A}");
    let next = parse(&format!(
        "{old}\naether:display_layout:device:PANEL-PATH-B = scrolling"
    ));
    load_fixture(&wm, &parse(&old)).unwrap();
    let a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    let reads = std::cell::Cell::new(0);
    let result = reconcile_fixture(&wm, || {
        let i = reads.replace(reads.get() + 1);
        if verify && i == 0 {
            return vec![Ok(a.clone())].into_iter();
        }
        if verify && i == 1 {
            // Both production locks were released for confirmation. Drive a real reload.
            load_fixture(&wm, &next).unwrap();
            assert_eq!(
                wm.lock().monitors()[1].display_layout_default,
                None,
                "stale grant during verification"
            );
        }
        vec![Err(win32_display_data::Error)].into_iter()
    });
    assert_eq!(result.is_ok(), verify);
    load_fixture(&wm, &next).unwrap();
    {
        let manager = wm.lock();
        assert!(manager.display_layout_inventory.is_empty());
        assert_eq!(manager.monitors().len(), 2);
        assert_eq!(
            manager.monitors()[0].display_layout_default,
            Some(DefaultLayout::Rows)
        );
        assert_eq!(manager.monitors()[1].display_layout_default, None);
    }
    connect(&wm, vec![a, device(22, "PANEL-PATH-B", None)]);
    assert_eq!(
        wm.lock().monitors()[1].display_layout_default,
        Some(DefaultLayout::Scrolling)
    );
}

#[test]
#[cfg(launcher_placement)]
fn ownership_launcher_partial_work_does_not_consume_handle_renewal_receipt() {
    for full in [false, true] {
        *cache().lock() = Default::default();
        let wm = physical_displays();
        load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
        wm.lock().monitors_mut()[0].workspaces_mut()[0].name = Some("partial".into());
        DISPLAY_PLACEMENTS.lock().clear();
        *RELOAD_CONFIG_INPUT.lock() = Some(parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}")));
        *FAIL_DISPLAY_PLACEMENT.lock() = Some("partial".into());
        assert!(reload(&wm).is_err());
        *FAIL_DISPLAY_PLACEMENT.lock() = None;
        {
            let mut manager = wm.lock();
            let ws = &mut manager.monitors_mut()[0].workspaces_mut()[0];
            let owed = ws.placement_identity.get().expect("failed display retile owns a receipt");
            ws.update_overview_tiles().unwrap();
            assert_eq!(ws.placement_identity.get(), Some(owed));
            assert!(ws.update_launcher_tiles(17, (19,23), &|| false, None).is_err());
            ws.update_launcher_tiles(17, (19,23), &|| true, None).unwrap();
            assert_eq!(ws.placement_identity.get(), Some(owed));
            INITIAL_CONFIGURATION_LOADED.store(false, Ordering::SeqCst);
            let skipped = (ws.update(), ws.update_after_display_layout_change(), ws.update_launcher_tiles(17, (19,23), &|| true, None));
            INITIAL_CONFIGURATION_LOADED.store(true, Ordering::SeqCst);
            assert!(skipped.0.is_err() && skipped.1.is_err() && skipped.2.is_err());
            assert_eq!(ws.placement_identity.get(), Some(owed));
            if full { ws.update().unwrap(); assert!(ws.placement_identity.get().is_none()); }
        }
        connect(&wm, vec![device(22, "PANEL-PATH-B", None), device(33, "PANEL-PATH-A", Some("Maker:Portrait:007"))]);
        assert_eq!(wm.lock().monitors()[0].id,33);
        let expected = if full {vec![]} else {vec![("partial".into(),Layout::Default(DefaultLayout::Rows))]};
        assert_eq!(*DISPLAY_PLACEMENTS.lock(),expected);
        assert!(wm.lock().monitors()[0].workspaces()[0].placement_identity.get().is_none());
        assert!(wm.lock().display_layout_rules.pending_placements.is_empty());
    }
}

#[test]
fn ownership_scoped_placement_retry_follows_verified_handle_renewal() {
    for case in ["replacement monitor", "replacement workspace", "survivor"] {
        *cache().lock() = Default::default();
        let wm = physical_displays();
        load_fixture(&wm, &parse(BASE_LAYOUTS)).unwrap();
        {
            let mut manager = wm.lock();
            for (monitor, name) in manager.monitors_mut().iter_mut().zip(["owner", "peer"]) {
                monitor.workspaces_mut()[0].name = Some(name.into());
            }
        }
        DISPLAY_PLACEMENTS.lock().clear();
        PLACE_ATTEMPTS.lock().clear();
        *RELOAD_CONFIG_INPUT.lock() = Some(parse(&format!("{BASE_LAYOUTS}{ROWS_ON_A}")));
        *FAIL_DISPLAY_PLACEMENT.lock() = Some("owner".into());
        assert!(reload(&wm).is_err());
        *FAIL_DISPLAY_PLACEMENT.lock() = None;
        let peer = device(22, "PANEL-PATH-B", None);
        let mut observed = device(33, "PANEL-PATH-A", Some("Maker:Portrait:007"));
        // Neither absence nor a duplicate handle is evidence for rebinding.
        connect(&wm, vec![]);
        connect(
            &wm,
            vec![
                peer.clone(),
                observed.clone(),
                device(33, "OTHER-PORT", Some("foreign")),
            ],
        );
        assert!(wm.lock().display_layout_inventory.is_empty());
        assert_eq!(wm.lock().monitors()[0].id, 11);
        assert!(DISPLAY_PLACEMENTS.lock().is_empty());
        assert!(PLACE_ATTEMPTS.lock().is_empty());
        if case == "replacement monitor" {
            // A foreign serial reuses the previous handle and device path.
            observed.hmonitor = 11;
            observed.serial_number_id = Some("foreign".into());
        } else if case == "replacement workspace" {
            let mut manager = wm.lock();
            let w = &mut manager.monitors_mut()[0].workspaces_mut()[0];
            *w = w.clone(); // Same visible fields, fresh runtime incarnation.
        }
        let global = GLOBAL_RETILES.load(Ordering::SeqCst);
        connect(&wm, vec![peer.clone(), observed.clone()]);
        let expected = if case == "survivor" {
            vec![("owner".to_owned(), Layout::Default(DefaultLayout::Rows))]
        } else {
            vec![]
        };
        assert_eq!(
            *DISPLAY_PLACEMENTS.lock(),
            expected,
            "{case}: scoped placement on accepted observation"
        );
        let native = if case == "replacement monitor" {
            vec![11]
        } else {
            vec![]
        };
        assert_eq!(
            *PLACE_ATTEMPTS.lock(),
            native,
            "{case}: only a fresh monitor gets ordinary topology placement"
        );
        connect(&wm, vec![peer, observed.clone()]);
        reload(&wm).unwrap();
        assert_eq!(
            *DISPLAY_PLACEMENTS.lock(),
            expected,
            "{case}: duplicate scoped placement"
        );
        assert_eq!(
            *PLACE_ATTEMPTS.lock(),
            native,
            "{case}: duplicate topology placement"
        );
        assert_eq!(GLOBAL_RETILES.load(Ordering::SeqCst), global);
        let manager = wm.lock();
        let live = manager
            .monitors()
            .iter()
            .find(|m| m.id == observed.hmonitor)
            .unwrap();
        let w = &live.workspaces()[0];
        if case == "replacement monitor" {
            assert_eq!(w.name, None);
            assert_eq!(w.layout_retiles, 0);
        } else {
            assert_eq!(w.name.as_deref(), Some("owner"));
            assert_eq!(w.layout_retiles, if case == "survivor" { 2 } else { 1 });
        }
        let peer = manager.monitors().iter().find(|m| m.id == 22).unwrap();
        assert_eq!(peer.workspaces()[0].layout_retiles, 0);
    }
}

#[test]
fn ownership_review_placement_retry_uses_only_accepted_live_owner() {
    for case in ["renew", "replace", "select", "reveal"] {
        *cache().lock() = Default::default();
        let wm = physical_displays();
        let peer = device(22, "PANEL-PATH-B", None);
        let mut a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
        let original = a.clone();
        named_slot(&mut wm.lock().monitors_mut()[0], "selected");
        connect(&wm, vec![peer.clone()]);
        // The configured copy/template must not displace genuine departure custody.
        insert_in_monitor_cache("Maker:Portrait:007", Monitor::default());
        let replacement = device(99, "DIFFERENT-PORT", Some("other"));
        connect(&wm, vec![peer.clone(), replacement]);
        FAIL_PLACE_ON.store(11, Ordering::SeqCst);
        FOCUS_LOADS.lock().clear();
        PLACE_ATTEMPTS.lock().clear();
        connect(&wm, vec![peer.clone(), a.clone()]);
        assert_eq!(&*FOCUS_LOADS.lock(), &[(11, false)]);
        assert_eq!(&*PLACE_ATTEMPTS.lock(), &[11]);
        assert!(cache().lock().pending.contains_key(&11));
        connect(&wm, vec![]);
        connect(&wm, vec![peer.clone(), a.clone(), a.clone()]);
        assert_eq!(&*PLACE_ATTEMPTS.lock(), &[11]);
        let slot = wm
            .lock()
            .monitors()
            .iter()
            .position(|m| m.id == 11)
            .unwrap();
        match case {
            "renew" => {
                a.hmonitor = 77;
                a.device_path = target_path("NEW-PORT");
            }
            "replace" => a.serial_number_id = Some("replacement".into()),
            "select" => wm.lock().monitors_mut()[slot].focus_workspace(0).unwrap(),
            "reveal" => wm.lock().monitors_mut()[slot].desktop_reveal.0 = true,
            _ => unreachable!(),
        }
        connect(&wm, vec![peer.clone(), a.clone()]);
        let expected: &[isize] = match case {
            "renew" => &[11, 77],
            "replace" => &[11, 11],
            _ => &[11],
        };
        // A fresh replacement gets one ordinary update, never the old debt as well.
        assert_eq!(&*PLACE_ATTEMPTS.lock(), expected);
        assert_eq!(&*FOCUS_LOADS.lock(), &[(11, false)]);
        assert!(cache().lock().pending.is_empty());
        connect(&wm, vec![peer, a]);
        assert_eq!(&*PLACE_ATTEMPTS.lock(), expected);
        if case == "replace" {
            assert_eq!(wm.lock().monitors()[slot].workspaces().len(), 1);
            assert_eq!(
                cache().lock().entries[original.serial_number_id.as_ref().unwrap()]
                    .monitor
                    .workspaces()[1]
                    .name
                    .as_deref(),
                Some("selected")
            );
        }
    }
}

#[test]
fn ownership_review_survivor_placement_failure_cannot_starve_return() {
    *cache().lock() = Default::default();
    let wm = physical_displays();
    let peer = device(22, "PANEL-PATH-B", None);
    let a = device(11, "PANEL-PATH-A", Some("Maker:Portrait:007"));
    connect(&wm, vec![peer.clone()]);
    connect(
        &wm,
        vec![
            peer.clone(),
            device(33, "NEW-C", None),
            device(44, "NEW-D", None),
        ],
    );
    FAIL_PLACE_ON.store(22, Ordering::SeqCst);
    FOCUS_LOADS.lock().clear();
    PLACE_ATTEMPTS.lock().clear();
    connect(&wm, vec![peer.clone(), a.clone()]);
    assert_eq!(&*PLACE_ATTEMPTS.lock(), &[22, 11]);
    assert_eq!(&*FOCUS_LOADS.lock(), &[(11, true)]);
    assert!(cache().lock().pending.contains_key(&22));
    connect(&wm, vec![peer, a]);
    assert_eq!(&*PLACE_ATTEMPTS.lock(), &[22, 11, 22]);
    assert_eq!(&*FOCUS_LOADS.lock(), &[(11, true)]);
    assert!(cache().lock().pending.is_empty());
}
