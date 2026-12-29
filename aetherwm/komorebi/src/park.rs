//! Aether: hiding windows without Explorer.
//!
//! komorebi's `Cloak` hiding goes through Explorer's immersive shell. A shell which replaces
//! Explorer (Caelestia) has none, so cloaked hiding would fail. Instead, windows of hidden
//! workspaces are parked far off-screen with their size kept. DWM keeps drawing parked windows,
//! so their live thumbnails still work for the workspace slide animation (a minimized window
//! has no thumbnail, which is why `Minimize` hiding slid in empty workspaces).
//!
//! Parked windows and their places are also written to `aether-parked.json` in komorebi's data
//! directory, so that if komorebi stops without restoring them they are brought back the next
//! time it starts.

use crate::DATA_DIR;
use crate::WindowsApi;
use crate::hypr::binds::ModifierDragCompletion;
use crate::windows_api::ModifierRecovery;
use color_eyre::eyre;

use lazy_static::lazy_static;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE;
use windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
use windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER;
use windows::Win32::UI::WindowsAndMessaging::SetWindowPos;

/// Far enough away from any monitor; not -32000, which Windows uses for minimized windows
const PARK_X: i32 = -24000;
const PARK_Y: i32 = -24000;

pub(crate) type ParkOrigin = Arc<Mutex<Option<(i32, i32)>>>;

#[derive(Default)]
struct ParkState {
    // In-memory owner of these park/restore tickets. The disk recovery format is unchanged.
    owner: Option<(u32, u32)>,
    // Logical park intent, reserved before sampling at the native turn.
    active: Option<ParkOrigin>,
    // The origin that can recover the physical window after a process exit.
    // A newer park intent does not own this until it reaches the native lane.
    recovery: Option<ParkOrigin>,
    // The latest admitted restore, for deduplicating retries while it runs.
    restoring: Option<ParkOrigin>,
}

impl ParkState {
    fn empty(&self) -> bool {
        self.active.is_none() && self.recovery.is_none() && self.restoring.is_none()
    }
}

lazy_static! {
    static ref PARKED: Mutex<HashMap<isize, ParkState>> = Mutex::new(HashMap::new());
}

fn file() -> std::path::PathBuf {
    DATA_DIR.join("aether-parked.json")
}

fn save() {
    // Take the snapshot *after* getting our turn. An earlier writer delayed by a
    // busy HWND must not resurrect an origin already retired by a later turn.
    static WRITER: Mutex<()> = Mutex::new(());
    let _writer = WRITER.lock();
    let list: Vec<(isize, i32, i32)> = PARKED.lock()
        .iter()
        .filter_map(|(hwnd, state)| (*state.recovery.as_ref()?.lock()).map(|(x, y)| (*hwnd, x, y)))
        .collect();
    if let Ok(json) = serde_json::to_string(&list) {
        // Do not truncate a recoverable row if this process exits mid-save.
        let file = file();
        let temp = file.with_extension("json.tmp");
        if let Err(error) = std::fs::write(&temp, json).and_then(|()| std::fs::rename(&temp, file))
        {
            tracing::warn!(%error, "could not save parked window origins");
        }
    }
}

fn move_to(hwnd: isize, x: i32, y: i32) -> windows::core::Result<()> {
    unsafe {
        SetWindowPos(
            HWND(hwnd as _),
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
}

pub fn is_parked(hwnd: isize) -> bool {
    PARKED
        .lock()
        .get(&hwnd)
        .is_some_and(|state| state.active.is_some())
}

/// A pending restore or failed native move still owns the visibility backend,
/// even though it is no longer an active park for layout and drag purposes.
pub(crate) fn has_park_for_owner(hwnd: isize, owner: (u32, u32)) -> bool {
    PARKED
        .lock()
        .get(&hwnd)
        .is_some_and(|state| state.owner == Some(owner) && !state.empty())
}

/// An ordinary hide on a verified replacement starts its own visibility
/// history. Its later uncloak must not be refused by the old park ticket.
pub(crate) fn retire_replaced_park(hwnd: isize) {
    let mut parked = PARKED.lock();
    let Some(previous) = parked.get(&hwnd).and_then(|state| state.owner) else {
        return;
    };
    let owner = WindowsApi::window_thread_process_id(hwnd);
    if owner.0 == 0 || owner.1 == 0 || owner == previous {
        return;
    }
    if parked.remove(&hwnd).is_some_and(|state| state.recovery.is_some()) {
        drop(parked);
        save();
    }
}

// Reserve the ordered placement under the ledger lock, but never hold it across native writes or disk I/O.
pub fn park(hwnd: isize) {
    reserve_park_owned(hwnd, None, true)();
}

pub(crate) fn reserve_park_owned(hwnd: isize, expected: Option<(u32, u32)>, inline: bool) -> impl FnOnce() {
    let run = reserve_park_for_current(hwnd, expected, inline, expected.is_some());
    move || {
        if let Some(run) = run {
            run();
        }
    }
}

pub(crate) fn reserve_park_for_current(
    hwnd: isize,
    expected: Option<(u32, u32)>,
    inline: bool,
    stale_repair: bool,
) -> Option<impl FnOnce()> {
    let mut parked = PARKED.lock();
    let owner = WindowsApi::window_thread_process_id(hwnd);
    if expected.is_some_and(|expected| expected != owner || expected.0 == 0 || expected.1 == 0) {
        return None;
    }
    let state = parked.entry(hwnd).or_default();
    let mut retire_recovery = false;
    if owner.0 != 0 && owner.1 != 0 {
        if state.owner.is_some_and(|old| old != owner) {
            // A new native owner cannot inherit a retired HWND's park coordinates.
            retire_recovery = state.recovery.is_some();
            *state = ParkState::default();
        }
        state.owner = Some(owner);
    }
    let origin = Arc::clone(state.active.get_or_insert_with(Default::default));
    let provisional = Arc::clone(&origin);
    // Keep the existing synchronous path when idle, but reserve under the
    // ledger lock so unpark/recovery cannot slip between state and admission.
    let run = WindowsApi::reserve_park_placement(
        hwnd,
        owner,
        stale_repair,
        inline,
        move |place| {
            {
                let mut parked = PARKED.lock();
                let Some(state) = parked.get_mut(&hwnd) else {
                    return Ok(());
                };
                if !state
                    .active
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &origin))
                {
                    // Unpark revoked this intent before we changed native geometry.
                    return Ok(());
                }
                if origin.lock().is_none() {
                    let mut rect = RECT::default();
                    unsafe { GetWindowRect(HWND(hwnd as _), &mut rect) }?;
                    let point = if offscreen(&rect) {
                        // An earlier restore can fail, leaving the window physically parked.
                        state.recovery.as_ref().and_then(|old| *old.lock())
                    } else {
                        Some((rect.left, rect.top))
                    };
                    let Some(point) = point else {
                        state.active = None;
                        if state.empty() {
                            parked.remove(&hwnd);
                        }
                        return Ok(());
                    };
                    *origin.lock() = Some(point);
                }
                if !state
                    .recovery
                    .as_ref()
                    .is_some_and(|old| Arc::ptr_eq(old, &origin))
                {
                    state.recovery = Some(origin);
                    drop(parked);
                    save();
                }
            }
            place(PARK_X, PARK_Y)
        },
        move || {
            // A queued HWND may disappear before native validation. Do not leave a
            // phantom parked entry, but retain a restore point captured before an
            // attempted write (the write need not have been atomic on failure).
            let mut parked = PARKED.lock();
            if let Some(state) = parked.get_mut(&hwnd)
                && state
                    .active
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &provisional))
                && provisional.lock().is_none()
            {
                state.active = None;
                if state.empty() {
                    parked.remove(&hwnd);
                }
            }
        },
    );
    drop(parked);
    if retire_recovery {
        save();
    }
    Some(run)
}

/// Reassert an existing park without creating an entry or replacing its restore point.
/// Admit at the ledger boundary; settle natively on this HWND's placement writer.
pub(crate) fn repark_if_parked(
    hwnd: isize,
    completion: &mut Option<ModifierDragCompletion>,
) -> eyre::Result<bool> {
    let parked = PARKED.lock();
    let Some(drag) = completion.as_ref() else {
        return Ok(false);
    };
    let Some(recovery) = modifier_park(&parked, hwnd, drag) else {
        return Ok(false);
    };
    WindowsApi::defer_modifier_repair(hwnd, recovery, completion.take().unwrap())?;
    Ok(true)
}

// The writer validates the drag owner, but a reused HWND can still have the
// previous owner's park. Check both identities before admitting either repair.
fn modifier_park(
    parked: &HashMap<isize, ParkState>,
    hwnd: isize,
    drag: &ModifierDragCompletion,
) -> Option<ModifierRecovery> {
    use crate::window_manager_event::ModifierDragKind;
    let (ModifierDragKind::Move { owner } | ModifierDragKind::Resize { owner, .. }) = drag.1;
    let state = parked.get(&hwnd)?;
    if drag.0 != hwnd || state.owner != Some(owner) {
        return None;
    }
    Some(ModifierRecovery::Park {
        x: PARK_X,
        y: PARK_Y,
        origin: Arc::clone(state.active.as_ref()?),
    })
}

pub fn unpark(hwnd: isize) {
    unpark_with_mode(hwnd, true);
}

pub(crate) fn unpark_with_mode(hwnd: isize, inline: bool) {
    if let Ok(Some(run)) = reserve_unpark_for_owner(hwnd, inline, None) {
        run();
    }
}

/// Reserve a new restore or acknowledge an existing one. In either case,
/// quit can place its completion marker after the accepted restore.
/// A conflicting park owner refuses the inverse, not just the park backend.
pub(crate) fn reserve_unpark_for_owner(
    hwnd: isize,
    inline: bool,
    expected_owner: Option<(u32, u32)>,
) -> Result<Option<impl FnOnce()>, ()> {
    let mut parked = PARKED.lock();
    let Some(state) = parked.get_mut(&hwnd) else {
        return Ok(None);
    };
    // Ordinary restores must also carry the park's native identity, not
    // resample a recycled HWND and replay the previous owner's coordinates.
    let expected_owner = expected_owner.or(state.owner);
    if expected_owner.is_some_and(|owner| {
        state.owner != Some(owner) || WindowsApi::window_thread_process_id(hwnd) != owner
    }) {
        // A conflicting ticket is not permission to use a different backend.
        return Err(());
    }
    let origin = state.active.take().or_else(|| {
        if state.restoring.is_none() {
            state.recovery.clone()
        } else {
            None
        }
    });
    let run = if let Some(origin) = origin {
        state.restoring = Some(Arc::clone(&origin));
        let failed = Arc::clone(&origin);
        Some(WindowsApi::reserve_park_placement(
            hwnd,
            expected_owner.unwrap_or_else(|| WindowsApi::window_thread_process_id(hwnd)),
            false,
            inline,
            move |place| {
                if let Some(((x, y), recovery)) = prepare_restore(hwnd, &origin, expected_owner) {
                    // Never hold the park ledger through SetWindowPos or its callbacks.
                    place(x, y)?;
                    finish_restore(hwnd, &origin, Some(&recovery));
                } else {
                    finish_restore(hwnd, &origin, None);
                }
                Ok(())
            },
            move || finish_restore(hwnd, &failed, None),
        ))
    } else if state.restoring.is_some() {
        None // An earlier caller already owns the actual native turn.
    } else {
        return Ok(None);
    };
    drop(parked);
    Ok(Some(move || {
        if let Some(run) = run {
            run();
        }
    }))
}

fn prepare_restore(
    hwnd: isize,
    origin: &ParkOrigin,
    expected_owner: Option<(u32, u32)>,
) -> Option<((i32, i32), ParkOrigin)> {
    let mut parked = PARKED.lock();
    let state = parked.get_mut(&hwnd)?;
    if expected_owner.is_some_and(|owner| state.owner != Some(owner)) {
        return None;
    }
    let own_point = *origin.lock();
    if let Some(point) = own_point {
        // Canvas can supply a restore point before the park turn itself ran.
        // Publish it at this ordered turn, not over a recovery still in flight.
        if !state
            .recovery
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, origin))
        {
            state.recovery = Some(Arc::clone(origin));
            drop(parked);
            save();
        }
        Some((point, Arc::clone(origin)))
    } else {
        let recovery = state.recovery.as_ref()?;
        (*recovery.lock()).map(|point| (point, Arc::clone(recovery)))
    }
}

fn finish_restore(hwnd: isize, origin: &ParkOrigin, recovered: Option<&ParkOrigin>) {
    let mut parked = PARKED.lock();
    let Some(state) = parked.get_mut(&hwnd) else {
        return;
    };
    if state
        .restoring
        .as_ref()
        .is_some_and(|pending| Arc::ptr_eq(pending, origin))
    {
        state.restoring = None;
    }
    let cleared = recovered
        .zip(state.recovery.as_ref())
        .is_some_and(|(old, current)| Arc::ptr_eq(old, current));
    if cleared {
        state.recovery = None;
    }
    if state.empty() {
        parked.remove(&hwnd);
    }
    if cleared {
        drop(parked);
        save();
    }
}

/// A stack callback can park between the event's first ledger read and rollback
/// admission, without the WM lock. Select and admit under the same ledger lock.
pub(crate) fn recover_visible_preview(
    hwnd: isize,
    layout: crate::core::Rect,
    completion: ModifierDragCompletion,
) -> eyre::Result<()> {
    let parked = PARKED.lock();
    let recovery = modifier_park(&parked, hwnd, &completion).unwrap_or(ModifierRecovery::Layout(layout));
    WindowsApi::defer_modifier_repair(hwnd, recovery, completion)
}

/// Brings back windows a previous run left parked (it crashed or was killed)
pub fn restore_left_over() {
    let Ok(json) = std::fs::read_to_string(file()) else {
        return;
    };
    let Ok(list) = serde_json::from_str::<Vec<(isize, i32, i32)>>(&json) else {
        return;
    };
    let mut failed = Vec::new();
    for (hwnd, x, y) in list {
        if !unsafe { IsWindow(Some(HWND(hwnd as _))) }.as_bool() {
            continue;
        }
        let owner = WindowsApi::window_thread_process_id(hwnd);
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(HWND(hwnd as _), &mut rect) }.is_err()
            || offscreen(&rect) && move_to(hwnd, x, y).is_err()
        {
            failed.push((hwnd, x, y, owner));
        }
    }
    if failed.is_empty() {
        let _ = std::fs::remove_file(file());
    } else {
        // Startup failures remain eligible for recovery, including after a
        // later save for another HWND. They are not active park intents.
        let mut parked = PARKED.lock();
        for (hwnd, x, y, owner) in failed {
            let state = parked.entry(hwnd).or_default();
            state.owner = (owner.0 != 0 && owner.1 != 0).then_some(owner);
            state.recovery = Some(Arc::new(Mutex::new(Some((x, y)))));
        }
        drop(parked);
        save();
    }
}

pub(crate) fn is_physically_parked(hwnd: isize) -> bool {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as _), &mut rect) }.is_ok() && offscreen(&rect)
}

fn offscreen(rect: &RECT) -> bool {
    rect.left <= PARK_X / 2 && rect.top <= PARK_Y / 2
}

/// Where a parked window was before it was parked (its top-left corner)
pub fn original(hwnd: isize) -> Option<(i32, i32)> {
    PARKED
        .lock()
        .get(&hwnd)
        .and_then(|state| *state.active.as_ref()?.lock())
}

#[cfg(test)]
pub(crate) fn fixture_park(hwnd: isize, origin: (i32, i32)) -> windows::core::Result<impl Drop> {
    struct Entry(isize);
    impl Drop for Entry {
        fn drop(&mut self) {
            PARKED.lock().remove(&self.0);
        }
    }
    assert!(
        PARKED
            .lock()
            .insert(
                hwnd,
                ParkState {
                    owner: Some(WindowsApi::window_thread_process_id(hwnd)),
                    active: Some(Arc::new(Mutex::new(Some(origin)))),
                    ..ParkState::default()
                }
            )
            .is_none()
    );
    let entry = Entry(hwnd);
    // Exercise the real native park geometry without touching the user's park journal.
    move_to(hwnd, PARK_X, PARK_Y)?;
    Ok(entry)
}

/// Aether canvas: the place a parked window goes back to (it slid away before being parked)
pub fn set_original(hwnd: isize, x: i32, y: i32) {
    let parked = PARKED.lock();
    if let Some(state) = parked.get(&hwnd)
        && let Some(origin) = &state.active
    {
        *origin.lock() = Some((x, y));
        if state
            .recovery
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, origin))
        {
            drop(parked);
            save();
        }
    }
}

/// Aether canvas: forget a parked window without moving it (the caller places it itself)
pub fn forget(hwnd: isize) {
    let mut parked = PARKED.lock();
    let Some(state) = parked.get_mut(&hwnd) else {
        return;
    };
    let forgotten = state.active.take();
    // Canvas took responsibility for positioning this active park. It does
    // not own an older recovery record for a different, pending restore.
    let cleared = forgotten
        .as_ref()
        .zip(state.recovery.as_ref())
        .is_some_and(|(active, old)| Arc::ptr_eq(active, old));
    if cleared {
        state.recovery = None;
    }
    if state.empty() {
        parked.remove(&hwnd);
    }
    if cleared {
        drop(parked);
        save();
    }
}
