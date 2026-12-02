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
use crate::core::Rect;
use crate::monitor;
use crate::monitor::Monitor;
use crate::monitor_reconciliator::hidden::Hidden;
use crate::notify_subscribers;
use crate::state::State;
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

static MONITOR_CACHE: OnceLock<Mutex<HashMap<String, Monitor>>> = OnceLock::new();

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
    MONITOR_CACHE.get().is_none_or(|cache| cache.lock().values().all(Monitor::fits_numbered_workspaces))
}

fn cached_ring_for_display<'a>(
    cache: &'a HashMap<String, Monitor>,
    inventory: &[crate::hypr::display_layout::Identity],
    monitor: &Monitor,
) -> Option<(&'a String, &'a Monitor)> {
    // The key may be a preference, not the identity of the captured ring.
    let mut candidates = cache
        .iter()
        .filter(|(_, cached)| cached.id != 0 && same_physical_owner(inventory, monitor, cached));
    if let Some(candidate) = candidates.next() {
        return candidates.next().is_none().then_some(candidate);
    }
    // Static config templates have no captured physical owner. Keep their
    // explicitly keyed legacy lookup separate from live ring adoption.
    cache
        .get_key_value(&monitor.device_id)
        .filter(|(_, template)| template.id == 0)
        .or_else(|| {
            monitor.serial_number_id.as_ref().and_then(|serial| {
                cache
                    .get_key_value(serial)
                    .filter(|(_, template)| template.id == 0)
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
    cache: &HashMap<String, Monitor>,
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
                        cached.id != 0 && same_physical_owner(inventory, observed, cached)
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
    if attached.serial_number_id.is_some()
        || monitor
            .serial_number_id
            .as_ref()
            .is_some_and(|prior| DUPLICATE_MONITOR_SERIAL_IDS.read().contains(prior))
    {
        monitor
            .serial_number_id
            .clone_from(&attached.serial_number_id);
    }
    monitor.name.clone_from(&attached.name);
    monitor.size = attached.size;
    monitor.work_area_size = attached.work_area_size;
}

pub fn insert_in_monitor_cache(serial_or_device_id: &str, monitor: Monitor) {
    let dip = DISPLAY_INDEX_PREFERENCES.read();
    let mut dip_ids = dip.values();
    let preferred_id = if dip_ids.any(|id| id.eq(&monitor.device_id)) {
        monitor.device_id.clone()
    } else if dip_ids.any(|id| Some(id) == monitor.serial_number_id.as_ref()) {
        monitor.serial_number_id.clone().unwrap_or_default()
    } else {
        serial_or_device_id.to_string()
    };
    let mut monitor_cache = MONITOR_CACHE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock();

    monitor_cache.insert(preferred_id, monitor);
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
        cache.as_deref().unwrap_or(&empty),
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
            | MonitorNotification::DisplayConnectionChange => {
                tracing::debug!("handling display connection change notification");
                let mut monitor_cache = MONITOR_CACHE
                    .get_or_init(|| Mutex::new(HashMap::new()))
                    .lock();

                let (mut attached_devices, mut inventory) =
                    attached_display_devices(display_provider)?;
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
                        Ok(_) => continue 'receiver,
                        Err(e) => {
                            tracing::error!("failed to re-query display devices: {}", e);
                            continue 'receiver;
                        }
                    };
                    wm = wm_arc.lock();
                    monitor_cache = MONITOR_CACHE
                        .get_or_init(|| Mutex::new(HashMap::new()))
                        .lock();
                    verified_disconnection = true;
                }

                let initial_monitor_count = wm.monitors().len();
                let initial_focused_idx = wm.focused_monitor_idx();
                let Some(matches) = classify_live_displays(
                    wm.monitors(),
                    &attached_devices,
                    &inventory,
                    &monitor_cache,
                ) else {
                    // No accepted selector evidence for this sample. Keep the
                    // existing routing, defaults and rings until a later read
                    // can distinguish retention, replacement and disconnect.
                    wm.display_layout_inventory.clear();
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
                            cached_ring_for_display(&monitor_cache, &inventory, attached)?;
                        Some((attached.id, key.clone()))
                    })
                    .collect::<HashMap<_, _>>();
                for (monitor, matched) in wm.monitors_mut().iter_mut().zip(matches) {
                    if let Some(index) = matched {
                        refresh_live_display(monitor, &attached_devices[index]);
                    }
                }
                wm.display_layout_inventory = inventory;
                if removed_slots.is_empty() && unmatched_attached.iter().all(|unmatched| !unmatched)
                {
                    WindowsApi::rebuild_monitor_index_map(&mut wm);
                    crate::hypr::refresh_display_layouts(&mut wm, !verified_disconnection);
                    if verified_disconnection {
                        // Try to restore windows that might have been minimized
                        let offset = wm.work_area_offset;
                        for monitor in wm.monitors_mut() {
                            let focused_workspace_idx = monitor.focused_workspace_idx();

                            for (idx, workspace) in monitor.workspaces_mut().iter_mut().enumerate()
                            {
                                let is_focused_workspace = idx == focused_workspace_idx;

                                if is_focused_workspace {
                                    // Restore containers
                                    for container in workspace.containers_mut() {
                                        if let Some(window) = container.focused_window()
                                            && WindowsApi::is_window(window.hwnd)
                                        {
                                            tracing::debug!(
                                                "restoring window after transient removal: {}",
                                                window.hwnd
                                            );
                                            WindowsApi::restore_window(window.hwnd);
                                        } else if let Some(window) = container.focused_window() {
                                            tracing::debug!(
                                                "skipping restore of invalid window: {}",
                                                window.hwnd
                                            );
                                        }
                                    }

                                    // Restore maximized window
                                    if let Some(window) = &workspace.maximized_window
                                        && WindowsApi::is_window(window.hwnd)
                                    {
                                        WindowsApi::restore_window(window.hwnd);
                                    }

                                    // Restore monocle container
                                    if let Some(container) = &workspace.monocle_container
                                        && let Some(window) = container.focused_window()
                                        && WindowsApi::is_window(window.hwnd)
                                    {
                                        WindowsApi::restore_window(window.hwnd);
                                    }

                                    // Restore floating windows
                                    for window in workspace.floating_windows() {
                                        if WindowsApi::is_window(window.hwnd) {
                                            WindowsApi::restore_window(window.hwnd);
                                        }
                                    }
                                }
                            }

                            monitor.update_focused_workspace(offset)?;
                        }

                        border_manager::send_notification(None);
                    }
                    continue 'receiver;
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
                        let mut dip_ids = dip.values();
                        let preferred_id = if dip_ids.any(|id| id.eq(&m.device_id)) {
                            m.device_id.clone()
                        } else if dip_ids.any(|id| Some(id) == m.serial_number_id.as_ref()) {
                            m.serial_number_id.clone().unwrap_or_default()
                        } else {
                            id
                        };
                        disconnected.push((preferred_id, m.clone()));
                    }

                    wm.known_hwnds.retain(|i, _| !windows_to_remove.contains(i));
                    for &slot in removed_slots.iter().rev() {
                        wm.monitors_mut().remove(slot);
                    }
                    if !count_neutral {
                        let offset = wm.work_area_offset;
                        for monitor in wm.monitors_mut() {
                            monitor.update_focused_workspace(offset)?;
                        }
                    }
                }

                let post_removal_monitor_count = wm.monitors().len();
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

                let post_addition_monitor_count = wm.monitors().len();

                if post_addition_monitor_count > post_removal_monitor_count {
                    tracing::info!(
                        "monitor count mismatch ({post_removal_monitor_count} vs {post_addition_monitor_count}), adding connected monitors",
                    );

                    let known_hwnds = wm.known_hwnds.clone();
                    let offset = wm.work_area_offset;
                    let mouse_follows_focus = wm.mouse_follows_focus;
                    // Look in the updated state for new monitors
                    let manager = &mut *wm;
                    let inventory = &manager.display_layout_inventory;
                    let layout_rules = &manager.display_layout_rules;
                    for (i, m) in manager.monitors.elements_mut().iter_mut().enumerate() {
                        let device_id = &m.device_id;
                        if new_handles.contains(&m.id) {
                            let mut cache_hit = false;
                            let mut cached_id = String::new();
                            let display_layout_default = layout_rules.resolve(
                                inventory,
                                m.id,
                                device_id,
                                m.serial_number_id.as_deref(),
                            );
                            if let Some(id) = adoptions.get(&m.id)
                                && adoptions.values().filter(|key| *key == id).count() == 1
                                && let Some(cached) = monitor_cache.get(id)
                            {
                                cache_hit = true;
                                cached_id = id.clone();

                                tracing::info!(
                                    "found monitor and workspace configuration for {id} in the monitor cache, applying"
                                );

                                // Keep the configuration and remembered owner of the proven
                                // ring; use the new native coordinates and retire its reveal.
                                let mut returned = cached.clone();
                                refresh_live_display(&mut returned, m);
                                returned.desktop_reveal = Default::default();
                                *m = returned;

                                crate::hypr::refresh_cached_display_layout(
                                    m,
                                    display_layout_default,
                                );
                                let focused_workspace_idx = m.focused_workspace_idx();

                                for (j, workspace) in m.workspaces_mut().iter_mut().enumerate() {
                                    // If this is the focused workspace we need to show (restore) all
                                    // windows that were visible since they were probably minimized by
                                    // Windows.
                                    let is_focused_workspace = j == focused_workspace_idx;
                                    let focused_container_idx = workspace.focused_container_idx();

                                    let mut empty_containers = Vec::new();
                                    for (idx, container) in
                                        workspace.containers_mut().iter_mut().enumerate()
                                    {
                                        container.windows_mut().retain(|window| {
                                            window.exe().is_ok()
                                                && !known_hwnds.contains_key(&window.hwnd)
                                        });

                                        if container.windows().is_empty() {
                                            empty_containers.push(idx);
                                        }

                                        if is_focused_workspace {
                                            if let Some(window) = container.focused_window()
                                                && WindowsApi::is_window(window.hwnd)
                                            {
                                                tracing::debug!(
                                                    "restoring window: {}",
                                                    window.hwnd
                                                );
                                                WindowsApi::restore_window(window.hwnd);
                                            } else {
                                                // If the focused window was moved or removed by
                                                // the user after the disconnect then focus the
                                                // first window and show that one
                                                container.focus_window(0);

                                                if let Some(window) = container.focused_window()
                                                    && WindowsApi::is_window(window.hwnd)
                                                {
                                                    WindowsApi::restore_window(window.hwnd);
                                                }
                                            }
                                        }
                                    }

                                    // Remove empty containers
                                    for empty_idx in empty_containers {
                                        if empty_idx == focused_container_idx {
                                            workspace.remove_container(empty_idx);
                                        } else {
                                            workspace.remove_container_by_idx(empty_idx);
                                        }
                                    }

                                    if let Some(window) = &workspace.maximized_window {
                                        if window.exe().is_err()
                                            || known_hwnds.contains_key(&window.hwnd)
                                        {
                                            workspace.maximized_window = None;
                                        } else if is_focused_workspace
                                            && WindowsApi::is_window(window.hwnd)
                                        {
                                            WindowsApi::restore_window(window.hwnd);
                                        }
                                    }

                                    if let Some(container) = &mut workspace.monocle_container {
                                        container.windows_mut().retain(|window| {
                                            window.exe().is_ok()
                                                && !known_hwnds.contains_key(&window.hwnd)
                                        });

                                        if container.windows().is_empty() {
                                            workspace.monocle_container = None;
                                        } else if is_focused_workspace {
                                            if let Some(window) = container.focused_window()
                                                && WindowsApi::is_window(window.hwnd)
                                            {
                                                WindowsApi::restore_window(window.hwnd);
                                            } else {
                                                // If the focused window was moved or removed by
                                                // the user after the disconnect then focus the
                                                // first window and show that one
                                                container.focus_window(0);

                                                if let Some(window) = container.focused_window()
                                                    && WindowsApi::is_window(window.hwnd)
                                                {
                                                    WindowsApi::restore_window(window.hwnd);
                                                }
                                            }
                                        }
                                    }

                                    workspace.floating_windows_mut().retain(|window| {
                                        window.exe().is_ok()
                                            && !known_hwnds.contains_key(&window.hwnd)
                                    });

                                    if is_focused_workspace {
                                        for window in workspace.floating_windows() {
                                            if WindowsApi::is_window(window.hwnd) {
                                                WindowsApi::restore_window(window.hwnd);
                                            }
                                        }
                                    }

                                    // Apply workspace rules
                                    let mut workspace_matching_rules =
                                        WORKSPACE_MATCHING_RULES.lock();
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

                                // Restore windows from new monitor and update the focused
                                // workspace
                                if count_neutral && i != focused_monitor_idx {
                                    m.load_focused_workspace_passively()?;
                                } else {
                                    m.load_focused_workspace(mouse_follows_focus)?;
                                }
                                m.update_focused_workspace(offset)?;
                            }

                            if !cache_hit {
                                m.install_display_layout_default(display_layout_default);
                                if count_neutral {
                                    m.update_focused_workspace(offset)?;
                                }
                            }
                            // Entries in the cache should only be used once; remove the entry there was a cache hit
                            if cache_hit && !cached_id.is_empty() {
                                monitor_cache.remove(&cached_id);
                            }
                        }
                    }
                }
                // Let a proven returning ring consume its entry before a newly
                // departed panel at the same preferred path can replace it.
                for (key, monitor) in disconnected {
                    let key = if monitor_cache.get(&key).is_some_and(|prior| {
                        prior.id != 0 && prior.serial_number_id != monitor.serial_number_id
                    }) {
                        monitor.serial_number_id.clone().unwrap_or(key)
                    } else {
                        key
                    };
                    monitor_cache.insert(key, monitor);
                }
                // Reindex the existing focus without touching the surviving workspace.
                if !wm.monitors().is_empty() {
                    wm.monitors.focus(focused_monitor_idx);
                    if !count_neutral && !new_handles.is_empty() {
                        let workspace = wm.focused_workspace_idx()?;
                        wm.focus_workspace(workspace)?;
                    }
                }
                let final_count = wm.monitors().len();
                crate::hypr::refresh_display_layouts(
                    &mut wm,
                    count_neutral || post_removal_monitor_count == final_count,
                );

                if !count_neutral && post_removal_monitor_count != final_count {
                    wm.retile_all(true)?;
                    // Second retile to fix DPI/resolution related jank
                    wm.retile_all(true)?;
                }
                if post_removal_monitor_count != final_count {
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
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock();
        let retrieved_monitor = cache.get("TestMonitorID");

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
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock();

        // Check if Monitor 1 was found in the cache
        assert_eq!(
            cache.get("TestMonitorID"),
            Some(&m1),
            "Monitor cache should contain monitor 1"
        );

        // Check if Monitor 2 was found in the cache
        assert_eq!(
            cache.get("TestMonitorID2"),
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
        let result = attached_display_devices(display_provider).ok().map(|(monitors, _)| monitors);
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
