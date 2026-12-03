//! One grouped desktop visit across every live monitor, never saved slots.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

// Sampled with the visit so a no-activate click or a queued foreground event
// can retire a return without waiting for the WM command/event consumers.
static APP_INPUT: AtomicU64 = AtomicU64::new(0);
static OBSERVE_INPUT: AtomicBool = AtomicBool::new(false);
// This is armed only by a committed reveal in Hyprland mode, not by a
// workspace selection, unrelated command, or an unsuccessful reveal.
static MANAGED_PRESENTATION: AtomicBool = AtomicBool::new(false);

pub(crate) fn use_managed_presentation() {
    MANAGED_PRESENTATION.store(true, Ordering::Release);
}

pub(crate) fn managed_presentation() -> bool {
    MANAGED_PRESENTATION.load(Ordering::Acquire)
}

static ROUTE: AtomicU64 = AtomicU64::new(0);
static FOCUS_RECEIPTS: AtomicU64 = AtomicU64::new(1);
struct PendingForeground {
    id: u64,
    route: u64,
    hwnd: isize,
    owner: (u32, u32),
    presentation: bool,
    event_tick: u64,
}
static PENDING_FOREGROUND: std::sync::Mutex<Option<PendingForeground>> =
    std::sync::Mutex::new(None);

struct OverviewDropFence {
    owner: (u32, u32),
    settled_at: Arc<OnceLock<u64>>,
}

static OVERVIEW_DROP_FENCES: LazyLock<Mutex<HashMap<isize, OverviewDropFence>>> =
    LazyLock::new(Default::default);

/// Reject claims generated through the move's native hide/park turn, even when
/// the out-of-context hook only receives them under the *new* route epoch.
pub(crate) fn begin_overview_drop_fence(
    hwnd: isize,
    owner: (u32, u32),
) -> impl FnOnce(u64) + Send + 'static {
    let settled_at = Arc::new(OnceLock::new());
    OVERVIEW_DROP_FENCES.lock().unwrap().insert(
        hwnd,
        OverviewDropFence { owner, settled_at: Arc::clone(&settled_at) },
    );
    move |tick| {
        let _ = settled_at.set(tick);
    }
}

pub(crate) fn forget_destroyed_overview_drop(hwnd: isize, is_gone: impl FnOnce() -> bool) {
    let mut fences = OVERVIEW_DROP_FENCES.lock().unwrap();
    // A delayed Destroy must not drop a fence for a currently live HWND.
    if fences.contains_key(&hwnd) && is_gone() {
        fences.remove(&hwnd);
    }
}

pub(crate) fn route_changed() {
    // Launcher foreground receipts also exist before managed presentation starts.
    ROUTE.fetch_add(1, Ordering::AcqRel);
}

// Only raw SystemForeground, corroborated by a native read at ingress, can
// lend authority to a queued activation. No visibility event enters here.
pub(crate) fn observe_native_foreground(
    hwnd: isize,
    owner: (u32, u32),
    event_time: u32,
    received_at: u64,
) -> u64 {
    let id = FOCUS_RECEIPTS.fetch_add(1, Ordering::Relaxed);
    *PENDING_FOREGROUND.lock().unwrap() = Some(PendingForeground {
        id,
        route: ROUTE.load(Ordering::Acquire),
        hwnd,
        owner,
        presentation: managed_presentation(),
        // WinEvent carries the low 32 uptime bits from *generation*, not hook
        // delivery. Extend at ingress to survive wrap and long-lived fences.
        event_tick: extend_event_tick(event_time, received_at),
    });
    id
}

fn extend_event_tick(event_time: u32, received_at: u64) -> u64 {
    received_at.saturating_sub(u64::from((received_at as u32).wrapping_sub(event_time)))
}

#[cfg(test)]
#[test]
fn foreground_generation_tick_extends_across_uptime_wrap() {
    let wrap = u64::from(u32::MAX) + 1;
    assert_eq!(extend_event_tick(u32::MAX - 2, wrap + 3), wrap - 3);
    assert_eq!(extend_event_tick(2, wrap + 3), wrap + 2);
    assert_eq!(extend_event_tick(3, wrap + 3), wrap + 3);
}

pub(crate) fn native_foreground_fresh(id: u64, hwnd: isize, owner: (u32, u32)) -> bool {
    foreground_receipt_matches(id, hwnd, owner, false)
}

// A pre-Reveal receipt can corroborate first launcher admission only. Turning
// managed presentation on before dequeue must not promote an older receipt.
pub(crate) fn managed_native_foreground_fresh(id: u64, hwnd: isize, owner: (u32, u32)) -> bool {
    foreground_receipt_matches(id, hwnd, owner, true)
}

fn foreground_receipt_matches(id: u64, hwnd: isize, owner: (u32, u32), managed: bool) -> bool {
    PENDING_FOREGROUND
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|receipt| {
            receipt.id == id
                && (!managed || receipt.presentation)
                && receipt.route == ROUTE.load(Ordering::Acquire)
                && receipt.hwnd == hwnd
                && receipt.owner == owner
                && OVERVIEW_DROP_FENCES.lock().unwrap().get(&hwnd).is_none_or(|fence| {
                    // The same coarse tick is indistinguishable from fallback.
                    fence.owner != owner
                        || fence.settled_at.get().is_some_and(|&tick| receipt.event_tick > tick)
                })
        })
}

pub(crate) fn retire_native_foreground(id: u64) {
    let mut pending = PENDING_FOREGROUND.lock().unwrap();
    if pending.as_ref().is_some_and(|receipt| receipt.id == id) {
        *pending = None;
    }
}

pub(crate) struct NativeForegroundScope(pub u64);

impl Drop for NativeForegroundScope {
    fn drop(&mut self) {
        if self.0 != 0 {
            retire_native_foreground(self.0);
        }
    }
}

type RepairKey = (isize, (u32, u32));

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RepairForeground {
    Present(RepairKey),
    Absent,
    Indeterminate,
}

static DEFERRED_REPAIRS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashSet<RepairKey>>,
> = std::sync::LazyLock::new(Default::default);

// Native foreground can change before WinEvent ingress. It cannot grant a
// route, but it can veto a destructive repair. Share the sampling boundary
// with collection, so a losing foreground event cannot miss a lane deferral.
pub(crate) fn stale_repair_can_run(
    key: RepairKey,
    ticket: Option<&AtomicBool>,
    foreground: impl FnOnce() -> RepairForeground,
) -> bool {
    let mut deferred = DEFERRED_REPAIRS.lock().unwrap();
    if ticket.is_some_and(|ticket| !ticket.load(Ordering::Acquire)) {
        return false;
    }
    let protected = match foreground() {
        RepairForeground::Present(foreground) => foreground == key,
        RepairForeground::Absent => false,
        RepairForeground::Indeterminate => true,
    };
    if protected {
        deferred.insert(key);
    }
    !protected
}

pub(crate) fn take_unprotected_repairs(
    foreground: impl FnOnce() -> RepairForeground,
) -> Vec<RepairKey> {
    let mut deferred = DEFERRED_REPAIRS.lock().unwrap();
    if deferred.is_empty() {
        return Vec::new();
    }
    let protected = match foreground() {
        RepairForeground::Present(key) => Some(key),
        RepairForeground::Absent => None,
        RepairForeground::Indeterminate => return Vec::new(),
    };
    let mut ready = Vec::new();
    deferred.retain(|key| {
        let keep = Some(*key) == protected;
        if !keep {
            ready.push(*key);
        }
        keep
    });
    ready
}

type RepairTicket = std::sync::Weak<AtomicBool>;
static REPAIRS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<RepairKey, RepairTicket>>,
> = std::sync::LazyLock::new(Default::default);

pub(crate) fn stale_repair_ticket(hwnd: isize, owner: (u32, u32)) -> std::sync::Arc<AtomicBool> {
    let mut repairs = REPAIRS.lock().unwrap();
    repairs.retain(|_, ticket| ticket.strong_count() != 0);
    let slot = repairs.entry((hwnd, owner)).or_default();
    if let Some(ticket) = slot.upgrade() {
        return ticket;
    }
    let ticket = std::sync::Arc::new(AtomicBool::new(true));
    *slot = std::sync::Arc::downgrade(&ticket);
    ticket
}

// A real foreground commit supersedes already-queued visibility repairs.
// It does not prevent new repairs admitted after subsequent navigation.
pub(crate) fn cancel_stale_repairs(hwnd: isize, owner: (u32, u32)) {
    if let Some(ticket) = REPAIRS
        .lock()
        .unwrap()
        .remove(&(hwnd, owner))
        .and_then(|ticket| ticket.upgrade())
    {
        ticket.store(false, Ordering::Release);
    }
    DEFERRED_REPAIRS.lock().unwrap().remove(&(hwnd, owner));
}

pub(crate) fn observes_app_input() -> bool {
    OBSERVE_INPUT.load(Ordering::Acquire)
}

pub(crate) fn note_app_input() {
    APP_INPUT.fetch_add(1, Ordering::Release);
}

pub(crate) fn input_revision() -> u64 {
    // No native app/desktop hit testing before this action has been used.
    OBSERVE_INPUT.store(true, Ordering::Release);
    APP_INPUT.load(Ordering::Acquire)
}

#[derive(Debug)]
pub(crate) struct DisplayRoute {
    pub monitor: isize,
    pub shown: NonZeroU64,
    // None means this output was already empty. It participates in validity,
    // but the grouped action does not change its selection or visibility.
    pub origin: Option<(NonZeroU64, Vec<crate::Window>)>,
}

#[derive(Debug)]
pub(crate) struct GroupVisit {
    pub id: NonZeroU64,
    pub routes: Vec<DisplayRoute>,
    input_revision: u64,
    live: AtomicBool,
}

impl GroupVisit {
    pub(crate) fn new(id: NonZeroU64, routes: Vec<DisplayRoute>, input_revision: u64) -> Self {
        Self {
            id,
            routes,
            input_revision,
            live: AtomicBool::new(true),
        }
    }

    pub(crate) fn unchanged_input(&self, revision: u64) -> bool {
        self.input_revision == revision
    }

    pub(crate) fn retire(&self) {
        if self.live.swap(false, Ordering::AcqRel) {
            crate::desktop_foreground::retire(self.id);
        }
    }
}

/// Every displayed monitor holds the same visit. Ordinary navigation on any
/// one of them invalidates the entire group before changing its selection.
#[derive(Debug, Default)]
pub(crate) struct DesktopReveal(Option<std::sync::Arc<GroupVisit>>);

impl Clone for DesktopReveal {
    fn clone(&self) -> Self {
        // Monitor caches and exported state do not own a live visit.
        Self::default()
    }
}

impl PartialEq for DesktopReveal {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl DesktopReveal {
    pub(crate) fn begin(&mut self, visit: &std::sync::Arc<GroupVisit>) {
        self.0 = Some(std::sync::Arc::clone(visit));
    }

    pub(crate) fn clear(&mut self) {
        if let Some(visit) = self.0.take() {
            visit.retire();
        }
    }

    pub(crate) fn group(&self) -> Option<&std::sync::Arc<GroupVisit>> {
        self.0
            .as_ref()
            .filter(|visit| visit.live.load(Ordering::Acquire))
    }

    pub(crate) fn visit_id(&self) -> Option<NonZeroU64> {
        self.group().map(|visit| visit.id)
    }

    pub(crate) fn unchanged_input(&self, revision: u64) -> bool {
        self.group()
            .is_some_and(|visit| visit.unchanged_input(revision))
    }

    pub(crate) fn is_active(&self) -> bool {
        self.group().is_some()
    }
}

#[cfg(all(test, windows))]
#[test]
fn desktop_reveal_native_visibility_is_geometry_preserving() -> color_eyre::Result<()> {
    use crate::WindowsApi;
    use crate::desktop_settlement::Visibility;
    use std::sync::mpsc;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetWindowRect, WS_EX_NOACTIVATE, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::w;

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!("AetherDesktopRevealFixture"),
            WS_POPUP | WS_VISIBLE,
            20,
            30,
            150,
            110,
            None,
            None,
            None,
            None,
        )?
    };
    let app = hwnd.0 as isize;
    let checked = (|| -> color_eyre::Result<()> {
        let bounds = || -> windows::core::Result<RECT> {
            let mut rect = RECT::default();
            unsafe { GetWindowRect(hwnd, &mut rect)? };
            Ok(rect)
        };
        let before = bounds()?;
        let foreground = WindowsApi::foreground_window().ok();
        assert!(WindowsApi::is_window_visible(app));
        for show in [false, true] {
            let (result, done) = mpsc::channel();
            let owner = WindowsApi::window_thread_process_id(app);
            WindowsApi::reserve_desktop_visibility(app, owner, show, true, None, None, move |success| {
                let _ = result.send(success);
            })();
            assert_eq!(done.try_recv()?, Visibility::Applied);
            assert_eq!(WindowsApi::is_window_visible(app), show);
            assert!(!WindowsApi::is_iconic(app));
            assert_eq!(bounds()?, before);
            assert_eq!(WindowsApi::foreground_window().ok(), foreground);
        }
        Ok(())
    })();
    unsafe { DestroyWindow(hwnd)? };
    checked
}

/// Explicitly opt in on a disposable signed-in session. Unlike the geometry
/// fixture, this requires Win32 to grant real foreground before hiding it.
#[cfg(all(test, windows))]
#[test]
#[ignore = "changes foreground; requires an attended interactive Windows session"]
fn desktop_reveal_native_foreground_hide_accounts_for_actual_fallback() -> color_eyre::Result<()> {
    use crate::{WindowManager, WindowsApi, desktop_foreground};
    use crate::desktop_settlement::Visibility;
    use std::sync::mpsc;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::w;

    struct Owned(HWND);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }
    let make = |x| unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("AetherDesktopForegroundFixture"),
            WS_POPUP | WS_VISIBLE,
            x,
            30,
            150,
            110,
            None,
            None,
            None,
            None,
        )
        .map(Owned)
    };
    let peer = make(20)?;
    let app = make(200)?;
    let peer_hwnd = peer.0.0 as isize;
    let app_hwnd = app.0.0 as isize;
    WindowsApi::raise_and_focus_window(peer_hwnd)?;
    assert_eq!(WindowsApi::foreground_window()?, peer_hwnd);
    WindowsApi::raise_and_focus_window(app_hwnd)?;
    assert_eq!(WindowsApi::foreground_window()?, app_hwnd);
    let visit = crate::modifier_drag_route::WorkspaceRouteIdentity::default()
        .capture()
        .unwrap();
    desktop_foreground::start(visit, Some(app_hwnd));
    let (done, completed) = mpsc::channel();
    let owner = WindowsApi::window_thread_process_id(app_hwnd);
    WindowsApi::reserve_desktop_visibility(app_hwnd, owner, false, true, Some(visit), None, move |ok| {
        let _ = done.send(ok);
    })();
    assert_eq!(completed.try_recv()?, Visibility::Applied);
    assert!(!WindowsApi::is_window_visible(app_hwnd));
    assert!(WindowsApi::is_window_visible(peer_hwnd));
    let raw_foreground = WindowsApi::foreground_window().ok();
    let actual_app = raw_foreground.filter(|&hwnd| {
        WindowsApi::is_window_visible(hwnd) && WindowManager::desktop_foreground_app(hwnd)
    });
    if let Some(fallback) = actual_app {
        assert_ne!(fallback, app_hwnd);
        desktop_foreground::observe_app(fallback); // delayed delivery of the actual HWND
        println!("native foreground: visible fallback");
    } else {
        println!("native foreground: no visible foreground app (retained hidden app: {})", raw_foreground == Some(app_hwnd));
    }
    let accepted = desktop_foreground::accepts(visit, actual_app);
    assert_eq!(accepted, Some(true), "the reveal must not invalidate itself");
    let (done, completed) = mpsc::channel();
    WindowsApi::reserve_desktop_visibility(app_hwnd, owner, true, true, None, None, move |ok| {
        let _ = done.send(ok);
    })();
    assert_eq!(completed.try_recv()?, Visibility::Applied);
    assert!(WindowsApi::is_window_visible(app_hwnd));
    desktop_foreground::retire(visit);
    Ok(())
}
