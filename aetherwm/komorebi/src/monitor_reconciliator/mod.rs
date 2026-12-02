#![deny(clippy::unwrap_used, clippy::expect_used)]

use crate::DISPLAY_INDEX_PREFERENCES;
use crate::DUPLICATE_MONITOR_SERIAL_IDS;
use crate::Notification;
use crate::NotificationEvent;
use crate::WORKSPACE_MATCHING_RULES;
use crate::WindowManager;
use crate::WindowsApi;
use crate::border_manager;
use crate::config_generation::WorkspaceMatchingRule;
use crate::container::Container;
use crate::core::Rect;
use crate::modifier_drag_route::WorkspaceRouteIdentity;
use crate::monitor;
use crate::monitor::Monitor;
use crate::monitor_reconciliator::hidden::Hidden;
use crate::notify_subscribers;
use crate::state::State;
use crate::window::Window;
use crate::workspace::Workspace;
use crossbeam_channel::Receiver;
use crossbeam_channel::Sender;
use crossbeam_utils::atomic::AtomicConsume;
use parking_lot::Mutex;
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicI64;
use std::sync::atomic::Ordering;

pub mod hidden;

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(tag = "type", content = "content")]
pub enum MonitorNotification {
    ResolutionScalingChanged,
    WorkAreaChanged,
    DisplayConnectionChange,
    EnteringSuspendedState,
    ResumingFromSuspendedState,
    SessionLocked,
    SessionUnlocked,
}

static ACTIVE: AtomicBool = AtomicBool::new(true);

/// Timestamp (epoch millis) of the last DisplayConnectionChange notification.
/// Used to suppress OS-initiated window minimizes during transient display events.
static LAST_DISPLAY_CHANGE_TIMESTAMP: AtomicI64 = AtomicI64::new(0);

static CHANNEL: OnceLock<(Sender<MonitorNotification>, Receiver<MonitorNotification>)> =
    OnceLock::new();

type WindowOwners = HashMap<isize, (u32, u32)>;

#[derive(Clone)]
struct CachedMonitor {
    monitor: Monitor,
    // Only a real detach acquires HWND custody. Config also stores snapshots
    // of *live* preferred monitors and ownerless templates for absent ones.
    detached: Option<WindowOwners>,
}

#[derive(Clone, Copy)]
enum NativeStage {
    Load,
    Place,
}

struct NativeWork {
    stage: NativeStage,
    workspace: Option<std::num::NonZeroU64>,
}

#[derive(Default)]
struct MonitorCache {
    entries: HashMap<String, CachedMonitor>,
    pending: HashMap<isize, NativeWork>,
}

static MONITOR_CACHE: OnceLock<Mutex<MonitorCache>> = OnceLock::new();

pub fn channel() -> &'static (Sender<MonitorNotification>, Receiver<MonitorNotification>) {
    CHANNEL.get_or_init(|| crossbeam_channel::bounded(20))
}

fn event_tx() -> Sender<MonitorNotification> {
    channel().0.clone()
}

fn event_rx() -> Receiver<MonitorNotification> {
    channel().1.clone()
}

pub fn send_notification(notification: MonitorNotification) {
    if matches!(
        notification,
        MonitorNotification::DisplayConnectionChange
            | MonitorNotification::ResumingFromSuspendedState
            | MonitorNotification::SessionUnlocked
    ) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        LAST_DISPLAY_CHANGE_TIMESTAMP.store(now, Ordering::SeqCst);
    }

    if event_tx().try_send(notification).is_err() {
        tracing::warn!("channel is full; dropping notification")
    }
}

/// Returns true if a display connection change event was received within the
/// last `grace_period` duration. This is used by the event processor to avoid
/// treating OS-initiated minimizes (caused by transient monitor disconnects)
/// as user-initiated minimizes.
pub fn display_change_in_progress(grace_period: std::time::Duration) -> bool {
    let last = LAST_DISPLAY_CHANGE_TIMESTAMP.load(Ordering::SeqCst);
    if last == 0 {
        return false;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    (now - last) < grace_period.as_millis() as i64
}

/// Called with the WM lock, matching the reconciliator's WM -> cache order.
pub(crate) fn cached_monitors_fit_numbered_workspaces() -> bool {
    MONITOR_CACHE.get().is_none_or(|cache| {
        cache
            .lock()
            .entries
            .values()
            .all(|entry| entry.monitor.fits_numbered_workspaces())
    })
}

fn cached_ring_for_display<'a>(
    cache: &'a HashMap<String, CachedMonitor>,
    inventory: &[crate::hypr::display_layout::Identity],
    monitor: &Monitor,
) -> Option<(&'a String, &'a CachedMonitor)> {
    // The key may be a preference, not the identity of the captured ring.
    let mut candidates = cache.iter().filter(|(_, cached)| {
        cached.detached.is_some() && same_physical_owner(inventory, monitor, &cached.monitor)
    });
    if let Some(candidate) = candidates.next() {
        return candidates.next().is_none().then_some(candidate);
    }
    // Static config templates have no captured physical owner. Keep their
    // explicitly keyed legacy lookup separate from live ring adoption.
    cache
        .get_key_value(&monitor.device_id)
        .filter(|(_, template)| template.monitor.id == 0 && template.detached.is_none())
        .or_else(|| {
            monitor.serial_number_id.as_ref().and_then(|serial| {
                cache
                    .get_key_value(serial)
                    .filter(|(_, template)| template.monitor.id == 0 && template.detached.is_none())
            })
        })
}

fn same_physical_owner(
    inventory: &[crate::hypr::display_layout::Identity],
    observed: &Monitor,
    prior: &Monitor,
) -> bool {
    crate::hypr::display_layout::same_cached_display(
        inventory,
        observed.id,
        &observed.device_id,
        observed.serial_number_id.as_deref(),
        &prior.device_id,
        prior.serial_number_id.as_deref(),
    )
}

/// A missing entry in an accepted plan is a retirement; an ambiguous plan
/// grants no authority to refresh, route, retire or readopt any ring.
fn classify_live_displays(
    live: &std::collections::VecDeque<Monitor>,
    attached: &[Monitor],
    inventory: &[crate::hypr::display_layout::Identity],
    cache: &HashMap<String, CachedMonitor>,
) -> Option<Vec<Option<usize>>> {
    // One HMONITOR can be reported by multiple target records. That is logical
    // presence, not proof of a physical owner (even if all records agree).
    // Do not classify it as a disconnect or select a representative target.
    if inventory.iter().enumerate().any(|(i, entry)| {
        inventory[..i]
            .iter()
            .any(|prior| prior.handle == entry.handle)
    }) {
        return None;
    }

    let mut claims = vec![false; attached.len()];
    let mut matches = Vec::with_capacity(live.len());
    for prior in live {
        let mut matched = None;
        for (index, (observed, entry)) in attached.iter().zip(inventory).enumerate() {
            // An unidentified ring can continue at its exact logical handle,
            // without turning that handle into cache or selector evidence.
            let unidentified = prior.id == observed.id
                && prior.device_id == observed.device_id
                && !crate::hypr::display_layout::stable_id(&prior.device_id)
                && prior.serial_number_id.is_none()
                && entry.serial.is_none();
            if unidentified || same_physical_owner(inventory, observed, prior) {
                if matched.is_some()
                    || claims[index]
                    || cache.values().any(|cached| {
                        cached.detached.is_some()
                            && same_physical_owner(inventory, observed, &cached.monitor)
                    })
                {
                    // Live and captured rings use the same evidence. In
                    // particular a weak path hit cannot choose between them.
                    return None;
                }
                claims[index] = true;
                matched = Some(index);
            }
        }
        if matched.is_none()
            && inventory.iter().any(|entry| {
                let same_port = crate::hypr::display_layout::stable_id(&prior.device_id)
                    && prior.device_id.eq_ignore_ascii_case(&entry.device);
                let stable_serial = |id: &&str| crate::hypr::display_layout::stable_id(id);
                let serials = prior
                    .serial_number_id
                    .as_deref()
                    .filter(stable_serial)
                    .zip(entry.serial.as_deref().filter(stable_serial));
                // Still possibly present, but the evidence was not unique.
                // A single observation with a known conflicting serial is
                // instead positive evidence that the old owner is gone.
                (prior.id == entry.handle || same_port || serials.is_some_and(|(a, b)| a == b))
                    && !serials.is_some_and(|(a, b)| a != b)
            })
        {
            return None;
        }
        matches.push(matched);
    }
    Some(matches)
}

fn refresh_live_display(monitor: &mut Monitor, attached: &Monitor) {
    monitor.id = attached.id;
    monitor.device.clone_from(&attached.device);
    monitor.device_id.clone_from(&attached.device_id);
    // An EDID read can temporarily omit a serial. Keep the previously proven
    // owner so a subsequent different known serial still forces replacement.
    // A serial known to collide, however, must never be re-admitted as unique.
    let serial = attached
        .serial_number_id
        .as_deref()
        .filter(|id| crate::hypr::display_layout::stable_id(id));
    if serial.is_some()
        || monitor
            .serial_number_id
            .as_ref()
            .is_some_and(|prior| DUPLICATE_MONITOR_SERIAL_IDS.read().contains(prior))
    {
        monitor.serial_number_id = serial.map(str::to_owned);
    }
    monitor.name.clone_from(&attached.name);
    monitor.size = attached.size;
    monitor.work_area_size = attached.work_area_size;
}

fn window_owner(hwnd: isize) -> Option<(u32, u32)> {
    let (pid, tid) = WindowsApi::window_thread_process_id(hwnd);
    (pid != 0 && tid != 0).then_some((pid, tid))
}

fn retain_stack(container: &mut Container, admit: &mut impl FnMut(&Window) -> bool) {
    let selected = container.focused_window().map(|w| w.hwnd);
    container.windows_mut().retain(admit);
    let selected = container
        .windows()
        .iter()
        .position(|w| Some(w.hwnd) == selected);
    container.focus_window(selected.unwrap_or(0));
}

/// Validate a captured ring while it is still private. Live membership and
/// existing reservations win; each accepted return reserves its HWNDs for
/// the rest of this topology, including other workspaces of the same ring.
fn admit_returned_windows(
    monitor: &mut Monitor,
    owners: Option<&WindowOwners>,
    claimed: &mut std::collections::HashSet<isize>,
) {
    let mut admit = |w: &Window| {
        !claimed.contains(&w.hwnd)
            && w.exe().is_ok()
            && owners
                .and_then(|owners| owners.get(&w.hwnd))
                .is_some_and(|&owner| window_owner(w.hwnd) == Some(owner))
            && claimed.insert(w.hwnd)
    };
    for workspace in monitor.workspaces_mut() {
        for container in workspace.containers_mut() {
            retain_stack(container, &mut admit);
        }
        // A surviving member identifies its container even if locked columns
        // reorder during removal. Never try to preserve focus by raw index.
        let focused = workspace.focused_container_idx();
        let selected = workspace
            .containers()
            .get(focused)
            .and_then(Container::focused_window)
            .map(|w| w.hwnd);
        for idx in (0..workspace.containers().len()).rev() {
            if workspace.containers()[idx].windows().is_empty() {
                workspace.remove_container_by_idx(idx);
            }
        }
        let idx = selected
            .and_then(|hwnd| {
                workspace
                    .containers()
                    .iter()
                    .position(|c| c.focused_window().is_some_and(|w| w.hwnd == hwnd))
            })
            .unwrap_or_else(|| {
                focused
                    .saturating_sub(1)
                    .min(workspace.containers().len().saturating_sub(1))
            });
        workspace.focus_container(idx);
        if workspace
            .maximized_window
            .as_ref()
            .is_some_and(|w| !admit(w))
        {
            workspace.maximized_window = None;
        }
        if let Some(container) = &mut workspace.monocle_container {
            retain_stack(container, &mut admit);
            if container.windows().is_empty() {
                workspace.monocle_container = None;
            }
        }
        workspace.floating_windows_mut().retain(&mut admit);
    }
}

fn restore_visible_stack(container: &mut Container, allow_fallback: bool) {
    if let Some(window) = container.focused_window()
        && WindowsApi::is_window(window.hwnd)
    {
        WindowsApi::restore_window(window.hwnd);
        return;
    }
    if !allow_fallback {
        return;
    }
    container.focus_window(0);
    if let Some(window) = container.focused_window()
        && WindowsApi::is_window(window.hwnd)
    {
        WindowsApi::restore_window(window.hwnd);
    }
}

fn publish_returned_rules(monitor: &Monitor, i: usize) {
    let mut workspace_matching_rules = WORKSPACE_MATCHING_RULES.lock();
    for (j, workspace) in monitor.workspaces().iter().enumerate() {
        if let Some(rules) = workspace
            .workspace_config
            .as_ref()
            .and_then(|c| c.workspace_rules.as_ref())
        {
            for r in rules {
                workspace_matching_rules.push(WorkspaceMatchingRule {
                    monitor_index: i,
                    workspace_index: j,
                    matching_rule: r.clone(),
                    initial_only: false,
                });
            }
        }

        if let Some(rules) = workspace
            .workspace_config
            .as_ref()
            .and_then(|c| c.initial_workspace_rules.as_ref())
        {
            for r in rules {
                workspace_matching_rules.push(WorkspaceMatchingRule {
                    monitor_index: i,
                    workspace_index: j,
                    matching_rule: r.clone(),
                    initial_only: true,
                });
            }
        }
    }
}

fn restore_visible_members(monitor: &mut Monitor, allow_fallback: bool) {
    if let Some(workspace) = monitor.focused_workspace_mut() {
        for container in workspace.containers_mut() {
            restore_visible_stack(container, allow_fallback);
        }
        if let Some(window) = &workspace.maximized_window
            && WindowsApi::is_window(window.hwnd)
        {
            WindowsApi::restore_window(window.hwnd);
        }
        if let Some(container) = &mut workspace.monocle_container {
            restore_visible_stack(container, allow_fallback);
        }
        for window in workspace.floating_windows() {
            if WindowsApi::is_window(window.hwnd) {
                WindowsApi::restore_window(window.hwnd);
            }
        }
    }
}

impl NativeStage {
    fn identity(self, workspace: &mut Workspace) -> &mut WorkspaceRouteIdentity {
        match self {
            Self::Load => &mut workspace.drag_route_identity,
            Self::Place => &mut workspace.placement_identity,
        }
    }
}

fn native_work(monitor: &mut Monitor, stage: NativeStage) -> NativeWork {
    NativeWork {
        stage,
        workspace: monitor
            .focused_workspace_mut()
            .and_then(|w| stage.identity(w).capture()),
    }
}

// Commit each completed stage independently. A retry uses the live ring and its
// current selection, never an old HWND list, rule list or activation intent.
fn finish_native_work(
    wm: &mut WindowManager,
    pending: &mut HashMap<isize, NativeWork>,
    activate: &[isize],
) {
    let offset = wm.work_area_offset;
    let mouse_follows_focus = wm.mouse_follows_focus;
    for monitor in wm.monitors_mut() {
        let Some(work) = pending.get_mut(&monitor.id) else {
            continue;
        };
        if matches!(work.stage, NativeStage::Load) {
            let result = if activate.contains(&monitor.id) {
                monitor.load_focused_workspace(mouse_follows_focus)
            } else {
                monitor.load_focused_workspace_passively()
            };
            if let Err(error) = result {
                tracing::warn!(monitor = monitor.id, %error, "display load remains pending");
                continue;
            }
            *work = native_work(monitor, NativeStage::Place);
        }
        match monitor.update_focused_workspace(offset) {
            Ok(()) => {
                pending.remove(&monitor.id);
            }
            Err(error) => {
                tracing::warn!(monitor = monitor.id, %error, "display placement remains pending");
            }
        }
    }
}

pub fn insert_in_monitor_cache(serial_or_device_id: &str, mut monitor: Monitor) {
    monitor.startup_preference_serial = None;
    let dip = DISPLAY_INDEX_PREFERENCES.read();
    let preferred_id = if dip.values().any(|id| id.eq(&monitor.device_id)) {
        monitor.device_id.clone()
    } else if dip
        .values()
        .any(|id| Some(id) == monitor.serial_number_id.as_ref())
    {
        monitor.serial_number_id.clone().unwrap_or_default()
    } else {
        serial_or_device_id.to_string()
    };
    let mut monitor_cache = MONITOR_CACHE
        .get_or_init(|| Mutex::new(MonitorCache::default()))
        .lock();

    // Config may refresh its own snapshot, not supersede a disconnected ring.
    if !monitor_cache
        .entries
        .get(&preferred_id)
        .is_some_and(|entry| entry.detached.is_some())
    {
        monitor_cache.entries.insert(
            preferred_id,
            CachedMonitor {
                monitor,
                detached: None,
            },
        );
    }
}

fn attached_display_devices<F, I>(
    display_provider: F,
) -> color_eyre::Result<(Vec<Monitor>, Vec<crate::hypr::display_layout::Identity>)>
where
    F: Fn() -> I + Copy,
    I: Iterator<Item = Result<win32_display_data::Device, win32_display_data::Error>>,
{
    let mut attempts = 0;

    let (displays, errors) = loop {
        let (displays, errors): (Vec<_>, Vec<_>) = display_provider().partition(Result::is_ok);

        if errors.is_empty() {
            break (displays, errors);
        }

        for err in &errors {
            if let Err(e) = err {
                tracing::warn!(
                    "enumerating display in reconciliator (attempt {}): {:?}",
                    attempts + 1,
                    e
                );
            }
        }

        if attempts < 5 {
            attempts += 1;
            std::thread::sleep(std::time::Duration::from_millis(150));
            continue;
        }

        break (displays, errors);
    };

    if !errors.is_empty() {
        return Err(color_eyre::eyre::eyre!(
            "could not successfully enumerate all displays"
        ));
    }

    Ok(observed_displays(
        displays.into_iter().map(Result::unwrap).collect(),
    ))
}

/// Route a stale handle without rebinding the ring. Only reconciliation can
/// publish the new native identity and the layout inventory together.
pub(crate) fn monitor_index_for_observed_handle<I>(
    live: &std::collections::VecDeque<Monitor>,
    handle: isize,
    observed: I,
) -> Option<usize>
where
    I: Iterator<Item = Result<win32_display_data::Device, win32_display_data::Error>>,
{
    let (attached, inventory) = observed_displays(observed.collect::<Result<Vec<_>, _>>().ok()?);
    // The fallback can be called while reconciliation owns the cache lock.
    // In that case it cannot prove a stale-handle route independently.
    let empty = HashMap::new();
    let cache = match MONITOR_CACHE.get() {
        Some(cache) => Some(cache.try_lock()?),
        None => None,
    };
    classify_live_displays(
        live,
        &attached,
        &inventory,
        cache.as_ref().map(|cache| &cache.entries).unwrap_or(&empty),
    )?
    .into_iter()
    .position(|index| index.is_some_and(|index| attached[index].id == handle))
}

pub(crate) fn record_duplicate_serials(displays: &[win32_display_data::Device]) {
    // Raw aliases still count for selector uniqueness in the current sample.
    // Only distinct, individually unaliased handles establish a process-
    // lifetime collision. A target alias cannot poison a peer's serial.
    let mut first_handle = HashMap::new();
    for display in displays {
        if let Some(serial) = &display.serial_number_id
            && displays
                .iter()
                .filter(|other| other.hmonitor == display.hmonitor)
                .count()
                == 1
            && *first_handle.entry(serial).or_insert(display.hmonitor) != display.hmonitor
        {
            let mut dupes = DUPLICATE_MONITOR_SERIAL_IDS.write();
            if !dupes.contains(serial) {
                dupes.push(serial.clone());
            }
        }
    }
}

fn observed_displays(
    all_displays: Vec<win32_display_data::Device>,
) -> (Vec<Monitor>, Vec<crate::hypr::display_layout::Identity>) {
    record_duplicate_serials(&all_displays);

    let mut inventory = Vec::with_capacity(all_displays.len());
    let monitors = all_displays
        .into_iter()
        .map(|mut display| {
            let (device, device_id) = WindowsApi::monitor_device_ids(&display.device_path);
            inventory.push(crate::hypr::display_layout::Identity {
                handle: display.hmonitor,
                device: device_id.clone(),
                serial: display.serial_number_id.clone(),
            });

            let name = display.device_name.trim_start_matches(r"\\.\").to_string();
            let name = name.split('\\').collect::<Vec<_>>()[0].to_string();

            if let Some(id) = &display.serial_number_id {
                let dupes = DUPLICATE_MONITOR_SERIAL_IDS.read();
                if dupes.contains(id) {
                    display.serial_number_id = None;
                }
            }

            monitor::new(
                display.hmonitor,
                display.size.into(),
                display.work_area_size.into(),
                name,
                device,
                device_id,
                display.serial_number_id,
            )
        })
        .collect();
    (monitors, inventory)
}

pub fn listen_for_notifications(wm: Arc<Mutex<WindowManager>>) -> color_eyre::Result<()> {
    #[allow(clippy::expect_used)]
    Hidden::create("komorebi-hidden")?;

    tracing::info!("created hidden window to listen for monitor-related events");

    std::thread::spawn(move || {
        loop {
            match handle_notifications(wm.clone(), win32_display_data::connected_displays_all) {
                Ok(()) => {
                    tracing::warn!("restarting finished thread");
                }
                Err(error) => {
                    if cfg!(debug_assertions) {
                        tracing::error!("restarting failed thread: {:?}", error)
                    } else {
                        tracing::error!("restarting failed thread: {}", error)
                    }
                }
            }
        }
    });

    Ok(())
}

pub fn handle_notifications<F, I>(
    wm: Arc<Mutex<WindowManager>>,
    display_provider: F,
) -> color_eyre::Result<()>
where
    F: Fn() -> I + Copy,
    I: Iterator<Item = Result<win32_display_data::Device, win32_display_data::Error>>,
{
    tracing::info!("listening");

    let receiver = event_rx();

    'receiver: for notification in receiver {
        if !ACTIVE.load_consume()
            && matches!(
                notification,
                MonitorNotification::ResumingFromSuspendedState
                    | MonitorNotification::SessionUnlocked
            )
        {
            tracing::debug!(
                "reactivating reconciliator - system has resumed from suspended state or session has been unlocked"
            );

            ACTIVE.store(true, Ordering::SeqCst);
            border_manager::send_notification(None);
        }

        // Keep reference to Arc for potential re-locking
        let wm_arc = Arc::clone(&wm);
        let mut wm = wm.lock();

        let initial_state = State::from(wm.as_ref());

        match notification {
            MonitorNotification::EnteringSuspendedState | MonitorNotification::SessionLocked => {
                tracing::debug!(
                    "deactivating reconciliator until system resumes from suspended state or session is unlocked"
                );
                ACTIVE.store(false, Ordering::SeqCst);
            }
            MonitorNotification::WorkAreaChanged => {
                tracing::debug!("handling work area changed notification");
                let offset = wm.work_area_offset;
                for monitor in wm.monitors_mut() {
                    let mut should_update = false;

                    // Update work areas as necessary
                    if let Ok(reference) = WindowsApi::monitor(monitor.id)
                        && reference.work_area_size != monitor.work_area_size
                    {
                        monitor.work_area_size = Rect {
                            left: reference.work_area_size.left,
                            top: reference.work_area_size.top,
                            right: reference.work_area_size.right,
                            bottom: reference.work_area_size.bottom,
                        };

                        should_update = true;
                    }

                    if should_update {
                        tracing::info!("updated work area for {}", monitor.device_id);
                        monitor.update_focused_workspace(offset)?;
                        border_manager::send_notification(None);
                    } else {
                        tracing::debug!(
                            "work areas match, reconciliation not required for {}",
                            monitor.device_id
                        );
                    }
                }
            }
            MonitorNotification::ResolutionScalingChanged => {
                tracing::debug!("handling resolution/scaling changed notification");
                let offset = wm.work_area_offset;
                for monitor in wm.monitors_mut() {
                    let mut should_update = false;

                    // Update sizes and work areas as necessary
                    if let Ok(reference) = WindowsApi::monitor(monitor.id) {
                        if reference.work_area_size != monitor.work_area_size {
                            monitor.work_area_size = Rect {
                                left: reference.work_area_size.left,
                                top: reference.work_area_size.top,
                                right: reference.work_area_size.right,
                                bottom: reference.work_area_size.bottom,
                            };

                            should_update = true;
                        }

                        if reference.size != monitor.size {
                            monitor.size = Rect {
                                left: reference.size.left,
                                top: reference.size.top,
                                right: reference.size.right,
                                bottom: reference.size.bottom,
                            };

                            should_update = true;
                        }
                    }

                    if should_update {
                        tracing::info!(
                            "updated monitor resolution/scaling for {}",
                            monitor.device_id
                        );

                        monitor.update_focused_workspace(offset)?;
                        border_manager::send_notification(None);
                    } else {
                        tracing::debug!(
                            "resolutions match, reconciliation not required for {}",
                            monitor.device_id
                        );
                    }
                }
            }
            // this is handled above if the reconciliator is paused but we should still check if
            // there were any changes to the connected monitors while the system was
            // suspended/locked.
            MonitorNotification::ResumingFromSuspendedState
            | MonitorNotification::SessionUnlocked
            | MonitorNotification::DisplayConnectionChange => 'connection: {
                tracing::debug!("handling display connection change notification");
                let mut monitor_cache = MONITOR_CACHE
                    .get_or_init(|| Mutex::new(MonitorCache::default()))
                    .lock();

                // The previous observation is no longer discovery evidence. Revoke
                // it under the WM lock, before either read can fail or confirmation
                // can release the lock. Incumbent bindings and live rings remain.
                wm.display_layout_inventory.clear();
                let (mut attached_devices, mut inventory) =
                    attached_display_devices(display_provider)?;
                // Retire the legacy selector at the first complete notification,
                // even if this topology is empty, ambiguous or needs verification.
                let mut retired_hint = false;
                for monitor in wm.monitors_mut() {
                    retired_hint |= monitor.startup_preference_serial.take().is_some();
                }
                if retired_hint {
                    WindowsApi::rebuild_monitor_index_map(&mut wm);
                }
                if attached_devices.is_empty() {
                    tracing::debug!(
                        "no devices found, skipping reconciliation to avoid breaking state"
                    );
                    continue 'receiver;
                }

                let mut verified_disconnection = false;
                if wm.monitors().len() > attached_devices.len() {
                    // Release both locks while a transient detach settles.
                    drop(wm);
                    drop(monitor_cache);
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    (attached_devices, inventory) = match attached_display_devices(display_provider)
                    {
                        Ok(devices) if !devices.0.is_empty() => devices,
                        Ok(_) => {
                            continue 'receiver;
                        }
                        Err(e) => {
                            tracing::error!("failed to re-query display devices: {}", e);
                            continue 'receiver;
                        }
                    };
                    wm = wm_arc.lock();
                    monitor_cache = MONITOR_CACHE
                        .get_or_init(|| Mutex::new(MonitorCache::default()))
                        .lock();
                    verified_disconnection = true;
                }

                let initial_monitor_count = wm.monitors().len();
                let initial_focused_idx = wm.focused_monitor_idx();
                let Some(matches) = classify_live_displays(
                    wm.monitors(),
                    &attached_devices,
                    &inventory,
                    &monitor_cache.entries,
                ) else {
                    // No accepted selector evidence for this sample. Keep the
                    // existing routing, defaults and rings until a later read
                    // can distinguish retention, replacement and disconnect.
                    continue 'receiver;
                };
                let focused_owner = matches
                    .get(initial_focused_idx)
                    .copied()
                    .flatten()
                    .map(|index| attached_devices[index].id);
                let mut unmatched_attached = vec![true; attached_devices.len()];
                let mut removed_slots = Vec::new();
                for (slot, matched) in matches.iter().copied().enumerate() {
                    if let Some(index) = matched {
                        unmatched_attached[index] = false;
                    } else {
                        removed_slots.push(slot);
                    }
                }
                // Select against the same pre-mutation cache and observation.
                // A captured ring or keyed template can be readopted only once.
                let adoptions = attached_devices
                    .iter()
                    .zip(&unmatched_attached)
                    .filter(|(_, unmatched)| **unmatched)
                    .filter_map(|(attached, _)| {
                        let (key, _) =
                            cached_ring_for_display(&monitor_cache.entries, &inventory, attached)?;
                        Some((attached.id, key.clone()))
                    })
                    .collect::<HashMap<_, _>>();
                // Transfer debt only through the accepted physical survivor map. This
                // also handles two native handles swapping or being reused.
                let manager = &mut *wm;
                let live = manager.monitors.elements();
                manager
                    .display_layout_rules
                    .rebind_pending_placements(|old| {
                        let slot = live.iter().position(|monitor| monitor.id == old)?;
                        Some(attached_devices[matches[slot]?].id)
                    });
                let mut old_pending = std::mem::take(&mut monitor_cache.pending);
                let mut changed_geometry = Vec::new();
                for (monitor, matched) in wm.monitors_mut().iter_mut().zip(matches) {
                    if let Some(index) = matched {
                        let attached = &attached_devices[index];
                        if let Some(work) = old_pending.remove(&monitor.id)
                            && !monitor.desktop_reveal.is_active()
                            && work.workspace.is_some()
                            && monitor
                                .focused_workspace_mut()
                                .and_then(|w| work.stage.identity(w).get())
                                == work.workspace
                        {
                            // The same live selection still owns presentation. Discard
                            // stale debt before admitting work for this observation.
                            monitor_cache.pending.insert(attached.id, work);
                        }
                        if monitor.size != attached.size
                            || monitor.work_area_size != attached.work_area_size
                        {
                            changed_geometry.push(attached.id);
                        }
                        refresh_live_display(monitor, attached);
                    }
                }
                wm.display_layout_inventory = inventory;
                if removed_slots.is_empty() && unmatched_attached.iter().all(|unmatched| !unmatched)
                {
                    WindowsApi::rebuild_monitor_index_map(&mut wm);
                    crate::hypr::refresh_display_layouts_for_geometry(
                        &mut wm,
                        &changed_geometry,
                        |id| verified_disconnection || monitor_cache.pending.contains_key(&id),
                    );
                    if verified_disconnection {
                        for monitor in wm.monitors_mut() {
                            restore_visible_members(monitor, false);
                            monitor_cache
                                .pending
                                .entry(monitor.id)
                                .or_insert_with(|| native_work(monitor, NativeStage::Place));
                        }
                        border_manager::send_notification(None);
                    }
                    finish_native_work(&mut wm, &mut monitor_cache.pending, &[]);
                    break 'connection;
                }

                let count_neutral = initial_monitor_count == attached_devices.len();
                let mut disconnected = Vec::new();
                if !removed_slots.is_empty() {
                    tracing::info!("removing disconnected monitors");
                    let mut windows_to_remove = Vec::new();
                    for &m_idx in &removed_slots {
                        let m = &wm.monitors()[m_idx];
                        let id = m
                            .serial_number_id
                            .as_ref()
                            .map_or(m.device_id.clone(), |sn| sn.clone());

                        let focused_workspace_idx = m.focused_workspace_idx();

                        for (idx, workspace) in m.workspaces().iter().enumerate() {
                            let is_focused_workspace = idx == focused_workspace_idx;
                            let focused_container_idx = workspace.focused_container_idx();
                            for (c_idx, container) in workspace.containers().iter().enumerate() {
                                let focused_window_idx = container.focused_window_idx();
                                for (w_idx, window) in container.windows().iter().enumerate() {
                                    windows_to_remove.push(window.hwnd);
                                    if is_focused_workspace
                                        && c_idx == focused_container_idx
                                        && w_idx == focused_window_idx
                                    {
                                        // Minimize the focused window since Windows might try
                                        // to move it to another monitor if it was focused.
                                        if window.is_focused() {
                                            window.minimize();
                                        }
                                    }
                                }
                            }

                            if let Some(maximized) = &workspace.maximized_window {
                                windows_to_remove.push(maximized.hwnd);
                                // Minimize the focused window since Windows might try
                                // to move it to another monitor if it was focused.
                                if maximized.is_focused() {
                                    maximized.minimize();
                                }
                            }

                            if let Some(container) = &workspace.monocle_container {
                                for window in container.windows() {
                                    windows_to_remove.push(window.hwnd);
                                }
                                if let Some(window) = container.focused_window() {
                                    // Minimize the focused window since Windows might try
                                    // to move it to another monitor if it was focused.
                                    if window.is_focused() {
                                        window.minimize();
                                    }
                                }
                            }

                            for window in workspace.floating_windows() {
                                windows_to_remove.push(window.hwnd);
                                // Minimize the focused window since Windows might try
                                // to move it to another monitor if it was focused.
                                if window.is_focused() {
                                    window.minimize();
                                }
                            }
                        }

                        // Remove any workspace_rules for this specific monitor
                        let mut workspace_rules = WORKSPACE_MATCHING_RULES.lock();
                        let mut rules_to_remove = Vec::new();
                        for (i, rule) in workspace_rules.iter().enumerate().rev() {
                            if rule.monitor_index == m_idx {
                                rules_to_remove.push(i);
                            }
                        }
                        for i in rules_to_remove {
                            workspace_rules.remove(i);
                        }

                        // Let's add their state to the cache for later, make sure to use what
                        // the user set as preference as the id.
                        let dip = DISPLAY_INDEX_PREFERENCES.read();
                        let preferred_id = if dip.values().any(|id| id.eq(&m.device_id)) {
                            m.device_id.clone()
                        } else if dip
                            .values()
                            .any(|id| Some(id) == m.serial_number_id.as_ref())
                        {
                            m.serial_number_id.clone().unwrap_or_default()
                        } else {
                            id
                        };
                        let owners = m
                            .workspaces()
                            .iter()
                            .flat_map(|w| w.member_windows())
                            .filter_map(|w| window_owner(w.hwnd).map(|owner| (w.hwnd, owner)))
                            .collect();
                        disconnected.push((
                            preferred_id,
                            CachedMonitor {
                                monitor: m.clone(),
                                detached: Some(owners),
                            },
                        ));
                    }

                    wm.known_hwnds.retain(|i, _| !windows_to_remove.contains(i));
                    for &slot in removed_slots.iter().rev() {
                        wm.monitors_mut().remove(slot);
                    }
                }

                let attached = attached_devices
                    .into_iter()
                    .zip(unmatched_attached)
                    .filter_map(|(device, unmatched)| unmatched.then_some(device));
                let vacancies = if count_neutral {
                    removed_slots.as_slice()
                } else {
                    &[]
                };
                let new_handles =
                    WindowsApi::append_attached_monitors(&mut wm, attached, vacancies);
                let focused_monitor_idx = focused_owner
                    .and_then(|id| wm.monitors().iter().position(|monitor| monitor.id == id))
                    .unwrap_or(initial_focused_idx.min(wm.monitors().len().saturating_sub(1)));

                // Commit all ring transfers under the model/cache locks before a
                // native load or placement can fail. Only consume entries for
                // monitors that append actually admitted, with a unique claim.
                let mut readopted = Vec::new();
                {
                    let manager = &mut *wm;
                    let mut claimed = std::collections::HashSet::new();
                    if !adoptions.is_empty() {
                        claimed.extend(manager.known_hwnds.keys().copied());
                        for survivor in manager
                            .monitors()
                            .iter()
                            .filter(|m| !new_handles.contains(&m.id))
                        {
                            for workspace in survivor.workspaces() {
                                claimed.extend(workspace.member_windows().map(|w| w.hwnd));
                            }
                        }
                    }
                    for m in manager.monitors.elements_mut() {
                        if !new_handles.contains(&m.id) {
                            continue;
                        }
                        let layout = manager.display_layout_rules.resolve(
                            &manager.display_layout_inventory,
                            m.id,
                            &m.device_id,
                            m.serial_number_id.as_deref(),
                        );
                        if let Some(key) = adoptions.get(&m.id)
                            && adoptions.values().filter(|other| *other == key).count() == 1
                            && let Some(CachedMonitor {
                                monitor: mut returned,
                                detached,
                            }) = monitor_cache.entries.remove(key)
                        {
                            tracing::info!("readopting cached workspace ring for {key}");
                            admit_returned_windows(&mut returned, detached.as_ref(), &mut claimed);
                            refresh_live_display(&mut returned, m);
                            returned.desktop_reveal = Default::default();
                            *m = returned;
                            crate::hypr::refresh_cached_display_layout(m, layout);
                            readopted.push(m.id);
                        } else {
                            m.install_display_layout_default(layout);
                        }
                    }
                }
                // Let a proven returning ring consume its entry before a newly
                // departed panel at the same preferred path can replace it.
                for (key, monitor) in disconnected {
                    let key = if monitor_cache.entries.get(&key).is_some_and(|prior| {
                        prior.detached.is_some()
                            && prior.monitor.serial_number_id != monitor.monitor.serial_number_id
                    }) {
                        monitor.monitor.serial_number_id.clone().unwrap_or(key)
                    } else {
                        key
                    };
                    monitor_cache.entries.insert(key, monitor);
                }
                if !wm.monitors().is_empty() {
                    wm.monitors.focus(focused_monitor_idx);
                }
                // Install the survivor policies before any fallible native load.
                // Count-changing removals/additions already place the survivors below.
                let topology_retile =
                    !count_neutral && (!removed_slots.is_empty() || !new_handles.is_empty());
                crate::hypr::refresh_display_layouts_for_geometry(
                    &mut wm,
                    &changed_geometry,
                    |id| topology_retile || monitor_cache.pending.contains_key(&id),
                );
                let mut activate = Vec::new();
                for (i, monitor) in wm.monitors_mut().iter_mut().enumerate() {
                    if readopted.contains(&monitor.id) {
                        publish_returned_rules(monitor, i);
                        restore_visible_members(monitor, true);
                        monitor_cache
                            .pending
                            .insert(monitor.id, native_work(monitor, NativeStage::Load));
                        if !count_neutral || i == focused_monitor_idx {
                            activate.push(monitor.id);
                        }
                    } else if (count_neutral && new_handles.contains(&monitor.id))
                        || (!count_neutral
                            && !removed_slots.is_empty()
                            && !new_handles.contains(&monitor.id))
                    {
                        monitor_cache
                            .pending
                            .entry(monitor.id)
                            .or_insert_with(|| native_work(monitor, NativeStage::Place));
                    }
                }
                finish_native_work(&mut wm, &mut monitor_cache.pending, &activate);
                if !count_neutral && !new_handles.is_empty() {
                    // Do not immediately replay an incomplete load as a focus change.
                    if !monitor_cache
                        .pending
                        .contains_key(&wm.monitors()[focused_monitor_idx].id)
                    {
                        let workspace = wm.focused_workspace_idx()?;
                        wm.focus_workspace(workspace)?;
                    }
                    if monitor_cache.pending.is_empty() {
                        // Legacy DPI stabilization on a fully restored topology.
                        wm.retile_all(true)?;
                        wm.retile_all(true)?;
                    } else {
                        // A broad retile would enter a failed ring before its
                        // load settles. Place the remaining fresh/surviving
                        // monitors independently, without replaying a return.
                        let offset = wm.work_area_offset;
                        for m in wm.monitors_mut() {
                            if !readopted.contains(&m.id)
                                && !monitor_cache.pending.contains_key(&m.id)
                                && let Err(error) = m.update_focused_workspace(offset)
                            {
                                tracing::warn!(monitor = m.id, %error, "display placement remains pending");
                                monitor_cache
                                    .pending
                                    .insert(m.id, native_work(m, NativeStage::Place));
                            }
                        }
                    }
                }
                if !new_handles.is_empty() {
                    border_manager::send_notification(None);
                }
            }
        }

        notify_subscribers(
            Notification {
                event: NotificationEvent::Monitor(notification),
                state: wm.as_ref().into(),
            },
            initial_state.has_been_modified(&wm),
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_manager_event::WindowManagerEvent;
    use crossbeam_channel::Sender;
    use crossbeam_channel::bounded;
    use std::path::PathBuf;
    use uuid::Uuid;
    use windows::Win32::Devices::Display::DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY;
    // NOTE: Using RECT instead of RECT since I get a mismatched type error. Can be updated if
    // needed.
    use windows::Win32::Foundation::RECT;

    // Creating a Mock Display Provider
    #[derive(Clone)]
    struct MockDevice {
        hmonitor: isize,
        device_path: String,
        device_name: String,
        device_description: String,
        serial_number_id: Option<String>,
        size: RECT,
        work_area_size: RECT,
        device_key: String,
        output_technology: Option<DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY>,
    }

    impl From<MockDevice> for win32_display_data::Device {
        fn from(mock: MockDevice) -> Self {
            win32_display_data::Device {
                hmonitor: mock.hmonitor,
                device_path: mock.device_path,
                device_name: mock.device_name,
                device_description: mock.device_description,
                serial_number_id: mock.serial_number_id,
                size: mock.size,
                work_area_size: mock.work_area_size,
                device_key: mock.device_key,
                output_technology: mock.output_technology,
            }
        }
    }

    // Creating a Window Manager Instance
    struct TestContext {
        socket_path: Option<PathBuf>,
    }

    impl Drop for TestContext {
        fn drop(&mut self) {
            if let Some(socket_path) = &self.socket_path {
                // Clean up the socket file
                if let Err(e) = std::fs::remove_file(socket_path) {
                    tracing::warn!("Failed to remove socket file: {}", e);
                }
            }
        }
    }

    fn setup_window_manager() -> (WindowManager, TestContext) {
        let (_sender, receiver): (Sender<WindowManagerEvent>, Receiver<WindowManagerEvent>) =
            bounded(1);

        // Temporary socket path for testing
        let socket_name = format!("komorebi-test-{}.sock", Uuid::new_v4());
        let socket_path = PathBuf::from(socket_name);

        // Create a new WindowManager instance
        let wm = match WindowManager::new(receiver, Some(socket_path.clone())) {
            Ok(manager) => manager,
            Err(e) => {
                panic!("Failed to create WindowManager: {e}");
            }
        };

        (
            wm,
            TestContext {
                socket_path: Some(socket_path),
            },
        )
    }

    #[test]
    fn test_send_notification() {
        // Create a monitor notification
        let notification = MonitorNotification::ResolutionScalingChanged;

        // Use the send_notification function to send the notification
        send_notification(notification);

        // Receive the notification from the channel
        let received = event_rx().try_recv();

        // Check if we received the notification and if it matches what we sent
        match received {
            Ok(notification) => {
                assert_eq!(notification, MonitorNotification::ResolutionScalingChanged);
            }
            Err(e) => panic!("Failed to receive MonitorNotification: {e}"),
        }
    }

    #[test]
    fn test_channel_bounded_capacity() {
        let (_, receiver) = channel();

        // Fill the channel to its capacity (20 messages)
        for _ in 0..20 {
            send_notification(MonitorNotification::WorkAreaChanged);
        }

        // Attempt to send another message (should be dropped)
        send_notification(MonitorNotification::ResolutionScalingChanged);

        // Verify the channel contains only the first 20 messages
        for _ in 0..20 {
            let notification = match receiver.try_recv() {
                Ok(notification) => notification,
                Err(e) => panic!("Failed to receive MonitorNotification: {e}"),
            };
            assert_eq!(
                notification,
                MonitorNotification::WorkAreaChanged,
                "Unexpected notification in the channel"
            );
        }

        // Verify that no additional messages are in the channel
        assert!(
            receiver.try_recv().is_err(),
            "Channel should be empty after consuming all messages"
        );
    }

    #[test]
    fn test_insert_in_monitor_cache() {
        let m = monitor::new(
            0,
            Rect::default(),
            Rect::default(),
            "Test Monitor".to_string(),
            "Test Device".to_string(),
            "Test Device ID".to_string(),
            Some("TestMonitorID".to_string()),
        );

        // Insert the monitor into the cache
        insert_in_monitor_cache("TestMonitorID", m.clone());

        // Retrieve the monitor from the cache
        let cache = MONITOR_CACHE
            .get_or_init(|| Mutex::new(MonitorCache::default()))
            .lock();
        let retrieved_monitor = cache.entries.get("TestMonitorID").map(|e| &e.monitor);

        // Check that the monitor was inserted correctly and matches the expected value
        assert_eq!(retrieved_monitor, Some(&m));
    }

    #[test]
    fn test_insert_two_monitors_cache() {
        let m1 = monitor::new(
            0,
            Rect::default(),
            Rect::default(),
            "Test Monitor".to_string(),
            "Test Device".to_string(),
            "Test Device ID".to_string(),
            Some("TestMonitorID".to_string()),
        );

        let m2 = monitor::new(
            0,
            Rect::default(),
            Rect::default(),
            "Test Monitor 2".to_string(),
            "Test Device 2".to_string(),
            "Test Device ID 2".to_string(),
            Some("TestMonitorID2".to_string()),
        );

        // Insert the first monitor into the cache
        insert_in_monitor_cache("TestMonitorID", m1.clone());

        // Insert the second monitor into the cache
        insert_in_monitor_cache("TestMonitorID2", m2.clone());

        // Retrieve the cache to check if the first and second monitors are present
        let cache = MONITOR_CACHE
            .get_or_init(|| Mutex::new(MonitorCache::default()))
            .lock();

        // Check if Monitor 1 was found in the cache
        assert_eq!(
            cache.entries.get("TestMonitorID").map(|e| &e.monitor),
            Some(&m1),
            "Monitor cache should contain monitor 1"
        );

        // Check if Monitor 2 was found in the cache
        assert_eq!(
            cache.entries.get("TestMonitorID2").map(|e| &e.monitor),
            Some(&m2),
            "Monitor cache should contain monitor 2"
        );
    }

    #[test]
    fn test_listen_for_notifications() {
        // Create a WindowManager instance for testing
        let (wm, _test_context) = setup_window_manager();

        // Start the notification listener
        let result = listen_for_notifications(Arc::new(Mutex::new(wm)));

        // Check if the listener started successfully
        assert!(result.is_ok(), "Failed to start notification listener");

        // Test sending a notification
        send_notification(MonitorNotification::DisplayConnectionChange);

        // Receive the notification from the channel
        let received = event_rx().try_recv();

        // Check if we received the notification and if it matches what we sent
        match received {
            Ok(notification) => {
                assert_eq!(notification, MonitorNotification::DisplayConnectionChange);
            }
            Err(e) => panic!("Failed to receive MonitorNotification: {e}"),
        }
    }

    #[test]
    fn test_attached_display_devices() {
        // Define mock display data
        let mock_monitor = MockDevice {
            hmonitor: 1,
            device_path: String::from(
                "\\\\?\\DISPLAY#ABC123#4&123456&0&UID0#{saucepackets-4321-5678-2468-abc123456789}",
            ),
            device_name: String::from("\\\\.\\DISPLAY1"),
            device_description: String::from("Display description"),
            serial_number_id: Some(String::from("SaucePackets123")),
            device_key: String::from("Mock Key"),
            size: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            work_area_size: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            output_technology: Some(DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY(0)),
        };

        // Create a closure to simulate the display provider
        let display_provider = || {
            vec![Ok::<win32_display_data::Device, win32_display_data::Error>(
                win32_display_data::Device::from(mock_monitor.clone()),
            )]
            .into_iter()
        };

        // Should contain the mock monitor
        let result = attached_display_devices(display_provider)
            .ok()
            .map(|(monitors, _)| monitors);
        if let Some(monitors) = result {
            // Check Number of monitors
            assert_eq!(monitors.len(), 1, "Expected one monitor");

            // hmonitor
            assert_eq!(monitors[0].id, 1);

            // device name
            assert_eq!(monitors[0].name, String::from("DISPLAY1"));

            // Device
            assert_eq!(monitors[0].device, String::from("ABC123"));

            // Device ID
            assert_eq!(
                monitors[0].device_id,
                String::from("ABC123-4&123456&0&UID0")
            );

            // Check monitor serial number id
            assert_eq!(
                monitors[0].serial_number_id,
                Some(String::from("SaucePackets123")),
            );
        } else {
            panic!("No monitors found");
        }
    }
}
