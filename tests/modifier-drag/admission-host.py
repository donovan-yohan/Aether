#!/usr/bin/env python3
"""Drive the shipping hook and drag workers with held native and WM stand-ins."""

import json
import os
from pathlib import Path
import subprocess
import tempfile

SRC = Path(__file__).resolve().parents[2] / "aetherwm/komorebi/src"


def between(text, start, end):
    _, found, rest = text.partition(start)
    body, stop, _ = rest.partition(end)
    if not found or not stop:
        raise ValueError(f"Missing Rust source boundaries: {start!r}, {end!r}")
    return found + body


def main():
    binds = (SRC / "hypr/binds.rs").read_text()
    events = (SRC / "window_manager_event.rs").read_text()
    start = between(binds, "pub fn start(", "/// Runs one dispatcher")
    native = between(binds, "fn grab_edges(", "static TABLE:").split("#[cfg(test)]", 1)[0]
    pieces = {
        "MOTION_PATH": json.dumps(str(SRC / "hypr/binds/drag_motion.rs"), ensure_ascii=False),
        "ROUTE_PATH": json.dumps(str(SRC / "modifier_drag_route.rs"), ensure_ascii=False),
        "LANE_PATH": json.dumps(str(SRC / "placement_lane.rs"), ensure_ascii=False),
        "DRAG": between(binds, "struct Drag {", "pub(crate) fn capture_modifier_release"),
        "SLOTS": between(binds, "static DRAG:", "static STARTED:"),
        "COMPLETION": between(binds, "static EATEN_BUTTONS:", "fn mod_bits("),
        "NATIVE_ADAPTER": native,
        "NATIVE_TYPES": "use drag_motion::Placed;" if "Result<Placed, ()>" in native else "",
        "EVENT_KIND": between(events, "pub enum ModifierDragKind", "#[derive(Debug, Copy, Clone, Serialize"),
        "WORKERS": between(start, "    for (name,", '\n\n    std::thread::Builder::new()\n        .name("hypr-binds-hook"'),
        "HOOK": between(binds, 'unsafe extern "system" fn mouse_proc(', "#[cfg(test)]"),
    }
    source = HARNESS
    for name, content in pieces.items():
        source = source.replace(f"/* {name} */", content)
    with tempfile.TemporaryDirectory(prefix="aether-admission-host-") as temp:
        harness = Path(temp) / "admission.rs"
        binary = Path(temp) / ("admission-host.exe" if os.name == "nt" else "admission-host")
        harness.write_text(source, encoding="utf-8")
        subprocess.run(["rustc", "--edition=2024", "-Dwarnings", "--test", str(harness),
                        "-o", str(binary)], check=True, timeout=30)
        return subprocess.run([str(binary)], timeout=20).returncode


HARNESS = r'''
#![allow(non_snake_case)]
use std::sync::{Mutex as StdMutex, MutexGuard, OnceLock, mpsc};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;
#[path = /* MOTION_PATH */]
mod drag_motion;
#[path = /* ROUTE_PATH */]
mod modifier_drag_route;
#[path = /* LANE_PATH */]
mod placement_lane;
use drag_motion::{DragGeometry, DragMailbox, DragMotion};
use modifier_drag_route::{ModifierRelease, Point, WorkspaceRouteIdentity};
/* NATIVE_TYPES */

struct Mutex<T>(StdMutex<T>);
impl<T> Mutex<T> {
    const fn new(value: T) -> Self { Self(StdMutex::new(value)) }
    fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
}
mod color_eyre { pub type Result<T> = std::result::Result<T, ()>; }
#[derive(Clone, Copy)]
struct POINT { x: i32, y: i32 }
#[repr(transparent)]
struct WPARAM(usize);
#[repr(transparent)]
struct LPARAM(isize);
#[repr(transparent)]
struct LRESULT(isize);
struct MSLLHOOKSTRUCT { pt: POINT, mouseData: u32 }
#[derive(Clone, Copy)]
enum MouseDrag { Move, Resize }
#[derive(Clone, Copy, Debug)]
/* EVENT_KIND */
#[derive(Debug)]
struct Window(isize);
impl From<isize> for Window {
    fn from(hwnd: isize) -> Self { Self(hwnd) }
}
#[derive(Debug)]
enum WindowManagerEvent { ModifierDragEnd(Window, ModifierRelease, ModifierDragKind) }
struct WindowsApi;
#[derive(Clone, Copy)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
impl WindowsApi {
    fn window_thread_process_id(hwnd: isize) -> (u32, u32) { (hwnd as u32, 1) }
    fn window_outer_origin(_: isize) -> color_eyre::Result<POINT> { Ok(POINT { x: 10, y: 20 }) }
    fn window_rect(_: isize) -> color_eyre::Result<Rect> {
        // The fixed test coordinates grab the lower-right corner.
        Ok(Rect { left: -250, top: -280, right: 400, bottom: 320 })
    }
    fn move_modifier_preview(hwnd: isize, _: (u32, u32), x: i32, y: i32) -> color_eyre::Result<()> {
        native_write(hwnd, (x, y));
        Ok(())
    }
    fn resize_modifier_preview(hwnd: isize, _: (u32, u32), rect: &Rect) -> color_eyre::Result<Rect> {
        native_write(hwnd, (rect.right, rect.bottom));
        Ok(*rect)
    }
}

/* DRAG */
/* SLOTS */
/* COMPLETION */

const HC_ACTION: u32 = 0;
const WM_LBUTTONDOWN: u32 = 0x201;
const WM_LBUTTONUP: u32 = 0x202;
const WM_RBUTTONDOWN: u32 = 0x204;
const WM_RBUTTONUP: u32 = 0x205;
const WM_MBUTTONDOWN: u32 = 0x207;
const WM_MBUTTONUP: u32 = 0x208;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_MOUSEWHEEL: u32 = 0x20a;
const SUPER: u8 = 8;
const ALT: u8 = 4;
static MODS: AtomicU8 = AtomicU8::new(SUPER);
fn held_mods() -> u8 { MODS.load(Ordering::SeqCst) }
static MOUSE_CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static OTHER_KEY: AtomicBool = AtomicBool::new(false);
struct Flags { mouse: bool }
struct Bind { flags: Flags, dispatcher: &'static str }
enum Trigger { Button(u8), Wheel(#[allow(dead_code)] i8) }
fn matching(trigger: Trigger, mods: u8, release: bool) -> Vec<Bind> {
    assert!(!release);
    match (trigger, mods) {
        (Trigger::Button(button @ (1 | 2)), SUPER) => {
            let dispatcher = if button == 1 { "movewindow" } else { "resizewindow" };
            vec![Bind { flags: Flags { mouse: true }, dispatcher }]
        }
        _ => vec![],
    }
}
fn queue(_: &Bind) { panic!("unexpected keyboard/dispatcher job") }
fn inject_mask() {}
fn root_window_at(point: POINT) -> isize { point.x as isize }
struct WindowManager;
impl WindowManager {
    fn desktop_foreground_app(hwnd: isize) -> bool { hwnd > 0 }
}
mod desktop_reveal {
    pub(super) fn observes_app_input() -> bool { false }
    pub(super) fn note_app_input() {}
}
fn draggable(hwnd: isize) -> bool { hwnd != 0 }
unsafe fn CallNextHookEx(_: Option<()>, _: i32, _: WPARAM, _: LPARAM) -> LRESULT { LRESULT(0) }
static RELEASE_WM: OnceLock<()> = OnceLock::new();
fn capture_modifier_release(_: &(), point: POINT) -> ModifierRelease {
    ModifierRelease::capture((point.x, point.y), 1, &mut WorkspaceRouteIdentity::default())
}
/* HOOK */
fn mouse(message: u32, x: i32, y: i32) -> isize {
    let info = MSLLHOOKSTRUCT { pt: POINT { x, y }, mouseData: 0 };
    unsafe { mouse_proc(HC_ACTION as i32, WPARAM(message as usize), LPARAM(&raw const info as isize)).0 }
}

const WAIT: Duration = Duration::from_secs(2);
struct NativeHold { entered: mpsc::Sender<()>, resume: mpsc::Receiver<()> }
static HOLD: Mutex<Option<NativeHold>> = Mutex::new(None);
static WRITES: Mutex<Vec<(isize, Point)>> = Mutex::new(Vec::new());
fn native_write(hwnd: isize, request: Point) {
    // As in WindowsApi's shipping preview, wait on the real per-HWND lane.
    placement_lane::wait(hwnd, move || {
        let hold = if hwnd == 101 { HOLD.lock().take() } else { None };
        if let Some(hold) = hold {
            hold.entered.send(()).unwrap();
            hold.resume.recv_timeout(WAIT * 3).unwrap();
        }
        WRITES.lock().push((hwnd, request));
    })
}
/* NATIVE_ADAPTER */
mod winevent_listener {
    use super::*;
    pub(super) static EVENTS: OnceLock<mpsc::SyncSender<WindowManagerEvent>> = OnceLock::new();
    pub(super) fn event_tx() -> mpsc::SyncSender<WindowManagerEvent> { EVENTS.get().unwrap().clone() }
}
fn start_workers() {
/* WORKERS */
}

#[test]
fn another_hwnd_gets_the_same_gesture_after_physical_release() {
    RELEASE_WM.set(()).unwrap();
    let (events, received) = mpsc::sync_channel(20);
    winevent_listener::EVENTS.set(events).unwrap();
    start_workers();

    for (down, up, other_down, other_up, resize) in [
        (WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, false),
        (WM_RBUTTONDOWN, WM_RBUTTONUP, WM_LBUTTONDOWN, WM_LBUTTONUP, true),
    ] {
        WRITES.lock().clear();
        let (enter, entered) = mpsc::channel();
        let (resume, held) = mpsc::channel();
        *HOLD.lock() = Some(NativeHold { entered: enter, resume: held });
        assert_eq!(mouse(down, 101, 10), 1);
        assert_eq!(mouse(WM_MOUSEMOVE, 150, 20), 0);
        entered.recv_timeout(WAIT).unwrap();
        // Before physical release, even a different button/window is ordinary input.
        assert_eq!(mouse(other_down, 102, 10), 0);
        assert_eq!(mouse(other_up, 102, 10), 0);
        assert!(DRAG.lock().is_some());
        mouse(WM_MOUSEMOVE, 170, 30); // Last resize sample; superseded by the up point on move.
        MODS.store(0, Ordering::SeqCst);
        assert_eq!(mouse(up, 190, 40), 1); // Consumed despite modifier already up.
        assert!(DRAG.lock().is_none());
        MODS.store(SUPER, Ordering::SeqCst);
        for (d, u) in [(down, up), (other_down, other_up)] {
            assert_eq!(mouse(d, 101, 10), 0, "the original HWND is still fenced");
            assert_eq!(mouse(u, 101, 10), 0);
        }
        assert_eq!(mouse(down, 0, 10), 0); // Non-app pass-through.
        assert_eq!(mouse(up, 0, 10), 0);
        let peer_down = mouse(down, 102, 10);
        if peer_down == 1 && resize { mouse(WM_MOUSEMOVE, 250, 50); }
        let peer_up = mouse(up, 290, 60);
        if peer_down == 1 {
            let WindowManagerEvent::ModifierDragEnd(Window(hwnd), release, kind) = received.recv_timeout(WAIT).unwrap();
            assert_eq!((hwnd, release.point, release.has_target()), (102, (290, 60), true));
            assert_eq!(matches!(kind, ModifierDragKind::Resize { .. }), resize);
            assert_eq!(*WRITES.lock(), [(102, if resize { (548, 360) } else { (198, 70) })]);
            assert!(matches!(received.try_recv(), Err(mpsc::TryRecvError::Empty)));
            // While both same-kind slots are occupied, a third pair goes through.
            assert_eq!(mouse(down, 103, 10), 0);
            assert_eq!(mouse(up, 103, 20), 0);
            // The other kind keeps independent capacity, but not for B's HWND.
            assert_eq!(mouse(other_down, 102, 10), 0);
            assert_eq!(mouse(other_up, 102, 20), 0);
            assert_eq!(mouse(other_down, 103, 10), 1);
            if !resize { mouse(WM_MOUSEMOVE, 350, 30); }
            assert_eq!(mouse(other_up, 390, 40), 1);
            let WindowManagerEvent::ModifierDragEnd(Window(other), other_release, other_kind) = received.recv_timeout(WAIT).unwrap();
            assert_eq!((other, other_release.point), (103, (390, 40)));
            assert_eq!(matches!(other_kind, ModifierDragKind::Move { .. }), resize);
            drop(ModifierDragCompletion(other, other_kind));
            drop(ModifierDragCompletion(hwnd, kind));
            // Reuse the spare before A settles; its receipt cannot release A.
            assert_eq!(mouse(down, 104, 10), 1);
            if resize { mouse(WM_MOUSEMOVE, 450, 70); }
            assert_eq!(mouse(up, 490, 80), 1);
            let WindowManagerEvent::ModifierDragEnd(Window(next), next_release, next_kind) = received.recv_timeout(WAIT).unwrap();
            assert_eq!((next, next_release.point), (104, (490, 80)));
            drop(ModifierDragCompletion(next, next_kind));
            assert_eq!(mouse(other_down, 101, 10), 0);
            assert_eq!(mouse(other_up, 101, 20), 0);
        }

        // Let the original native work exit even when running against the refusal baseline.
        resume.send(()).unwrap();
        let WindowManagerEvent::ModifierDragEnd(Window(hwnd), release, kind) = received.recv_timeout(WAIT).unwrap();
        assert_eq!((hwnd, release.point, release.has_target()), (101, (190, 40), true));
        let owner = match kind { ModifierDragKind::Resize { owner, .. } | ModifierDragKind::Move { owner } => owner };
        assert_eq!(owner, (101, 1));
        assert_eq!(matches!(kind, ModifierDragKind::Resize { .. }), resize);
        assert_eq!(mouse(other_down, 101, 10), 0, "publication is not apply/rollback");
        assert_eq!(mouse(other_up, 101, 10), 0);
        let (recovering, in_recovery) = mpsc::channel();
        let (finished, hold_recovery) = mpsc::channel();
        let completion = ModifierDragCompletion(hwnd, kind);
        placement_lane::dispatch(hwnd, false, None, move || {
            let _completion = completion;
            recovering.send(()).unwrap();
            hold_recovery.recv_timeout(WAIT * 3).unwrap();
        }, |_| {});
        in_recovery.recv_timeout(WAIT).unwrap();
        assert_eq!(mouse(down, 101, 10), 0, "the recovery still owns the original HWND");
        assert_eq!(mouse(up, 101, 10), 0);
        finished.send(()).unwrap();
        placement_lane::settled(hwnd).recv_timeout(WAIT).unwrap();
        assert_eq!((peer_down, peer_up), (1, 1), "same-kind drag on another HWND passed through after button-up");
        assert_eq!(*WRITES.lock(), [
            (102, if resize { (548, 360) } else { (198, 70) }),
            (103, if resize { (297, 50) } else { (647, 340) }),
            (104, if resize { (746, 380) } else { (396, 90) }),
            (101, if resize { (449, 330) } else { (59, 30) }),
            (101, if resize { (469, 340) } else { (99, 50) }),
        ]);
        assert_eq!(mouse(other_down, 101, 10), 1, "settlement reopens the original HWND");
        assert_eq!(mouse(other_up, 106, 10), 1);
        let WindowManagerEvent::ModifierDragEnd(Window(fresh), fresh_release, fresh_kind) = received.recv_timeout(WAIT).unwrap();
        assert_eq!((fresh, fresh_release.point), (101, (106, 10)));
        drop(ModifierDragCompletion(fresh, fresh_kind));
    }
}
'''


if __name__ == "__main__":
    raise SystemExit(main())
