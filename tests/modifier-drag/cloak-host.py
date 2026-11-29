#!/usr/bin/env python3
"""Exercise Window's cloak intents and real placement admission without Win32."""

import json
import os
from pathlib import Path
import shutil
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
    window = (SRC / "window.rs").read_text()
    api = (SRC / "windows_api.rs").read_text()
    win_methods = between(window, "    pub fn hide_with_border(", "    pub fn minimize(")
    cloak_api = between(api, "    pub(crate) fn cloak_window_", "    pub fn minimize_window(")
    submission = between(api, "\nfn submit_placement(", "\nimpl WindowsApi {")
    # Rust source accepts UTF-8 directly, not JSON's \uNNNN Unicode escapes.
    lane_path = json.dumps(str(SRC / "placement_lane.rs"), ensure_ascii=False)
    source = HARNESS.replace("LANE_PATH", lane_path)
    source = source.replace("WINDOW_METHODS", win_methods).replace("CLOAK_API", cloak_api)
    source = source.replace("PLACEMENT_SUBMISSION", submission)
    rustc = ["rustc"] if shutil.which("rustc") else ["rustup", "run", "stable", "rustc"]
    with tempfile.TemporaryDirectory(prefix="aether-cloak-host-") as temp:
        harness = Path(temp) / "cloak.rs"
        binary = Path(temp) / ("cloak-host.exe" if os.name == "nt" else "cloak-host")
        harness.write_text(source, encoding="utf-8")
        subprocess.run([*rustc, "--edition=2024", "-Dwarnings", "--test", str(harness),
                        "-o", str(binary)], check=True, timeout=30)
        return subprocess.run([str(binary)], timeout=15).returncode


HARNESS = r'''
#[path = LANE_PATH]
mod placement_lane;

use std::sync::{Mutex, mpsc::channel};
use std::thread::{ThreadId, current};
use std::time::Duration;

// The real visibility methods and submit/enqueue bodies are inserted below;
// only the platform calls and surrounding WM state are fixture collaborators.
extern crate self as windows;
extern crate self as eyre;
extern crate self as tracing;
type Result<T> = std::result::Result<T, ()>;
macro_rules! as_ptr { ($hwnd:expr) => { $hwnd }; }
macro_rules! debug { ($hwnd:ident, %$err:ident, $message:literal) => {{ let _ = ($hwnd, $err); }}; }
pub(crate) use debug;

#[allow(non_snake_case)]
mod Win32 { pub mod UI { pub mod WindowsAndMessaging {
    pub const SW_HIDE: i32 = 0;
    pub const SW_MINIMIZE: i32 = 6;
    pub const SW_SHOWNOACTIVATE: i32 = 4;
} } }

struct HWND(isize);
static WRITES: Mutex<Vec<(isize, i32, ThreadId)>> = Mutex::new(Vec::new());
mod com {
    pub fn cloak_available() -> bool { true }
    #[allow(non_snake_case)]
    pub fn SetCloak(hwnd: super::HWND, _kind: u32, flags: i32) {
        super::WRITES.lock().unwrap().push((hwnd.0, flags, super::current().id()));
    }
}
// On the predecessor the Window methods call this directly.
#[allow(unused_imports)]
use com::SetCloak;
mod park {
    pub fn is_parked(_: isize) -> bool { false }
    pub fn unpark_with_mode(_: isize, _: bool) { panic!("unexpected unpark") }
    pub fn park_with_mode(_: isize, _: bool) { panic!("unexpected park") }
}
mod border_manager {
    pub fn hide_border(_: isize) {}
    pub fn show_border(_: isize) {}
}
struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
}
#[allow(dead_code)]
enum HidingBehaviour { Hide, Minimize, Cloak }
static HIDING_BEHAVIOUR: Lock<HidingBehaviour> = Lock(Mutex::new(HidingBehaviour::Cloak));
static HIDDEN_HWNDS: Lock<Vec<isize>> = Lock(Mutex::new(Vec::new()));
struct Window { hwnd: isize }
impl Window {
    #[allow(dead_code)]
    fn hwnd(&self) -> HWND { HWND(self.hwnd) }
WINDOW_METHODS
}

struct WindowsApi;
struct WindowPlacementAnimation { owner: (u32, u32), ticket: placement_lane::Animation }
fn native_placement<F>(_: isize, _: (u32, u32), write: F) -> F { write }
PLACEMENT_SUBMISSION
impl WindowsApi {
    fn show_window_with_mode(_: isize, _: i32, _: bool) { panic!("unexpected ShowWindow") }
    fn window_thread_process_id(_: isize) -> (u32, u32) { (1, 1) }
CLOAK_API
}

const WATCHDOG: Duration = Duration::from_secs(2);

fn writes(hwnd: isize) -> Vec<(i32, ThreadId)> {
    WRITES.lock().unwrap().iter().filter(|w| w.0 == hwnd).map(|w| (w.1, w.2)).collect()
}

fn overlapping_intents(hwnd: isize, hide_first: bool, expected: [i32; 2]) {
    let (entered, entry) = channel();
    let (unblock, blocked) = channel();
    placement_lane::dispatch(hwnd, false, None, move || {
        entered.send(()).unwrap();
        blocked.recv_timeout(WATCHDOG).unwrap();
    }, |_| {});
    entry.recv_timeout(WATCHDOG).unwrap();

    // One producer issues ordinary sequential intents. The first is a canvas
    // slide completing; the next requests the opposite in a named workspace.
    if hide_first {
        Window { hwnd }.hide_with_mode(true, false);
        Window { hwnd }.restore();
    } else {
        Window { hwnd }.restore_with_mode(true, false);
        Window { hwnd }.hide();
    }
    let while_held = writes(hwnd);
    unblock.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();

    let after = writes(hwnd).into_iter().map(|(flag, _)| flag).collect::<Vec<_>>();
    assert_eq!(after, expected, "latest visibility must win; writes while held: {while_held:?}");
    assert!(while_held.is_empty(), "a visibility intent overtook placement");
}

#[test]
fn canvas_hide_then_named_restore_finishes_visible() {
    overlapping_intents(101, true, [2, 0]);
}

#[test]
fn canvas_restore_then_named_hide_finishes_hidden() {
    overlapping_intents(102, false, [0, 2]);
}

#[test]
fn ordinary_cloak_and_uncloak_are_synchronous_on_idle_lane() {
    let hwnd = 103;
    let caller = current().id();
    Window { hwnd }.hide();
    assert_eq!(writes(hwnd), [(2, caller)]);
    Window { hwnd }.restore();
    assert_eq!(writes(hwnd), [(2, caller), (0, caller)]);
}
'''


if __name__ == "__main__":
    raise SystemExit(main())
