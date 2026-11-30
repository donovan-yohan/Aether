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

lazy_static! {
    // Reserve the ledger entry at admission. Its original coordinates are
    // sampled at native turn, after all prior placements (including rollback).
    static ref PARKED: Mutex<HashMap<isize, ParkOrigin>> = Mutex::new(HashMap::new());
}

fn file() -> std::path::PathBuf {
    DATA_DIR.join("aether-parked.json")
}

fn save(parked: &HashMap<isize, ParkOrigin>) {
    let list: Vec<(isize, i32, i32)> = parked
        .iter()
        .filter_map(|(hwnd, origin)| (*origin.lock()).map(|(x, y)| (*hwnd, x, y)))
        .collect();
    if let Ok(json) = serde_json::to_string(&list) {
        let _ = std::fs::write(file(), json);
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
    PARKED.lock().contains_key(&hwnd)
}

pub fn park(hwnd: isize) {
    reserve_park(hwnd, true)();
}

pub(crate) fn reserve_park(hwnd: isize, inline: bool) -> impl FnOnce() {
    let mut parked = PARKED.lock();
    let origin = Arc::clone(parked.entry(hwnd).or_default());
    let provisional = Arc::clone(&origin);
    // Keep the existing synchronous path when idle, but reserve under the
    // ledger lock so unpark/recovery cannot slip between state and admission.
    let run = WindowsApi::reserve_park_placement(
        hwnd,
        inline,
        move || {
            let mut parked = PARKED.lock();
            if !parked
                .get(&hwnd)
                .is_some_and(|entry| Arc::ptr_eq(entry, &origin))
            {
                // Unpark revoked this intent before we changed native geometry.
                return None;
            }
            if origin.lock().is_none() {
                let mut rect = RECT::default();
                if unsafe { GetWindowRect(HWND(hwnd as _), &mut rect) }.is_err()
                    || rect.left <= PARK_X / 2 && rect.top <= PARK_Y / 2
                {
                    // No current window, or already off-screen without an owned restore point.
                    parked.remove(&hwnd);
                    return None;
                }
                *origin.lock() = Some((rect.left, rect.top));
                save(&parked);
            }
            Some((PARK_X, PARK_Y))
        },
        move || {
            // A queued HWND may disappear before native validation. Do not leave a
            // phantom parked entry, but retain a restore point captured before an
            // attempted write (the write need not have been atomic on failure).
            let mut parked = PARKED.lock();
            if parked
                .get(&hwnd)
                .is_some_and(|entry| Arc::ptr_eq(entry, &provisional))
                && provisional.lock().is_none()
            {
                parked.remove(&hwnd);
            }
        },
    );
    drop(parked);
    run
}

/// Reassert an existing park without creating an entry or replacing its restore point.
/// Admit at the ledger boundary; settle natively on this HWND's placement writer.
pub(crate) fn repark_if_parked(
    hwnd: isize,
    completion: &mut Option<ModifierDragCompletion>,
) -> eyre::Result<bool> {
    let parked = PARKED.lock();
    let Some(origin) = parked.get(&hwnd) else {
        return Ok(false);
    };
    WindowsApi::defer_modifier_repair(
        hwnd,
        ModifierRecovery::Park {
            x: PARK_X,
            y: PARK_Y,
            origin: Arc::clone(origin),
        },
        completion.take().unwrap(),
    )?;
    Ok(true)
}

pub fn unpark(hwnd: isize) {
    if let Some(run) = reserve_unpark(hwnd, true) {
        run();
    }
}

pub(crate) fn reserve_unpark(hwnd: isize, inline: bool) -> Option<impl FnOnce()> {
    let mut parked = PARKED.lock();
    let origin = parked.remove(&hwnd)?;
    save(&parked);
    Some(WindowsApi::reserve_park_placement(
        hwnd,
        inline,
        move || *origin.lock(),
        || {},
    ))
}

/// A stack callback can park between the event's first ledger read and rollback
/// admission, without the WM lock. Select and admit under the same ledger lock.
pub(crate) fn recover_visible_preview(
    hwnd: isize,
    layout: crate::core::Rect,
    completion: ModifierDragCompletion,
) -> eyre::Result<()> {
    let parked = PARKED.lock();
    let recovery = if let Some(origin) = parked.get(&hwnd) {
        ModifierRecovery::Park {
            x: PARK_X,
            y: PARK_Y,
            origin: Arc::clone(origin),
        }
    } else {
        ModifierRecovery::Layout(layout)
    };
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
    for (hwnd, x, y) in list {
        if !unsafe { IsWindow(Some(HWND(hwnd as _))) }.as_bool() {
            continue;
        }
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(HWND(hwnd as _), &mut rect) }.is_ok()
            && rect.left <= PARK_X / 2
            && rect.top <= PARK_Y / 2
        {
            let _ = move_to(hwnd, x, y);
        }
    }
    let _ = std::fs::remove_file(file());
}

/// Where a parked window was before it was parked (its top-left corner)
pub fn original(hwnd: isize) -> Option<(i32, i32)> {
    PARKED.lock().get(&hwnd).and_then(|origin| *origin.lock())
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
            .insert(hwnd, Arc::new(Mutex::new(Some(origin))))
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
    if let Some(place) = parked.get(&hwnd) {
        *place.lock() = Some((x, y));
        save(&parked);
    }
}

/// Aether canvas: forget a parked window without moving it (the caller places it itself)
pub fn forget(hwnd: isize) {
    let mut parked = PARKED.lock();
    if parked.remove(&hwnd).is_some() {
        save(&parked);
    }
}
