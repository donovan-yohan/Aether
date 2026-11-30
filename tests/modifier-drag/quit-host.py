#!/usr/bin/env python3
"""Exercise the production quit and final window restoration without Win32."""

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
    visibility = between(api, "    pub fn show_window(", "    pub fn minimize_window(")
    park_reservation = between(api, "    pub(crate) fn reserve_park_placement(",
                               "    pub(crate) fn defer_modifier_repair(")
    park = (SRC / "park.rs").read_text()
    park_types = between(park, "pub(crate) type ParkOrigin =", "\nlazy_static! {")
    park_types = park_types.replace("Arc<Mutex<", "Arc<Lock<")
    unpark = between(park, "pub(crate) fn reserve_unpark(", "/// A stack callback")
    main_source = (SRC / "main.rs").read_text()
    exit_tail = between(main_source, "    WindowManager::finish_shutdown(", "\n}")
    exit_tail = exit_tail.replace("std::process::exit", "exit_at_main_boundary")
    wm = (SRC / "window_manager.rs").read_text()
    finish = between(wm, "    pub fn finish_shutdown(", "    fn windows_for_restoration(")
    restore = between(wm, "    fn restore_windows(", "    #[tracing::instrument(skip(self))]")
    source = HARNESS.replace("LANE_PATH", json.dumps(str(SRC / "placement_lane.rs"), ensure_ascii=False))
    source = source.replace("QUIT_PATH", json.dumps(str(SRC / "quit.rs"), ensure_ascii=False))
    for placeholder, body in [("WINDOW_METHODS", win_methods), ("VISIBILITY_API", visibility),
                              ("PARK_RESERVATION", park_reservation), ("PARK_TYPES", park_types),
                              ("UNPARK", unpark),
                              ("FINISH_SHUTDOWN", finish), ("RESTORE_WINDOWS", restore)]:
        source = source.replace(placeholder, body)
    rustc = ["rustc"] if shutil.which("rustc") else ["rustup", "run", "stable", "rustc"]
    with tempfile.TemporaryDirectory(prefix="aether-quit-host-") as temp:
        harness = Path(temp) / "quit.rs"
        binary = Path(temp) / ("quit-host.exe" if os.name == "nt" else "quit-host")
        quit_fixture = Path(__file__).with_name("quit-fixture.rs").read_text()
        harness.write_text(source + quit_fixture.replace("MAIN_EXIT_TAIL!();", exit_tail), encoding="utf-8")
        subprocess.run([*rustc, "--edition=2024", "-Dwarnings", "--test", str(harness),
                        "-o", str(binary)], check=True, timeout=30)
        env = os.environ | {"AETHER_QUIT_FIXTURE_DIR": temp}
        return subprocess.run([str(binary), "--test-threads=1"], env=env, timeout=20).returncode


HARNESS = r'''
#[path = LANE_PATH]
mod placement_lane;
#[allow(dead_code)]
#[path = QUIT_PATH]
mod quit;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc::{Receiver, Sender, channel}};
use std::thread::{ThreadId, current};
use std::time::Duration;

// The real visibility methods and submit/enqueue bodies are inserted below;
// only the platform calls and surrounding WM state are fixture collaborators.
extern crate self as windows;
extern crate self as eyre;
extern crate self as tracing;
type Report = Box<dyn std::error::Error>;
type Result<T> = std::result::Result<T, Report>;
macro_rules! as_ptr { ($hwnd:expr) => { $hwnd }; }
macro_rules! debug { ($hwnd:ident, %$err:ident, $message:literal) => {{ let _ = ($hwnd, $err); }}; }
macro_rules! info { ($($tokens:tt)*) => {}; }
macro_rules! fixture_warn {
    (%$err:ident, $message:literal) => {{ let _ = $err; }};
    (hwnd = $hwnd:expr, %$err:ident, $message:literal) => {{ let _ = ($hwnd, $err); }};
}
macro_rules! error { ($hwnd:ident, $message:literal) => {{ $crate::note_exit_error($hwnd); }}; }
pub(crate) use {debug, error, fixture_warn as warn, info};

#[allow(non_snake_case)]
mod Win32 { pub mod UI { pub mod WindowsAndMessaging {
    pub const SW_HIDE: i32 = 0;
    pub const SW_MINIMIZE: i32 = 6;
    pub const SW_SHOWNOACTIVATE: i32 = 4;
} } }

struct HWND(isize);
static WRITES: Mutex<Vec<(isize, i32, ThreadId)>> = Mutex::new(Vec::new());
type Gate = (isize, i32, Sender<()>, Receiver<()>);
static HELD_NATIVE: Mutex<Option<Gate>> = Mutex::new(None);
static ADMITTED: Mutex<Option<(isize, Sender<()>)>> = Mutex::new(None);
static SLOW: Mutex<Option<(isize, Sender<()>)>> = Mutex::new(None);

fn note_exit_error(hwnd: isize) {
    let mut slow = SLOW.lock().unwrap();
    if slow.as_ref().is_some_and(|(target, _)| *target == hwnd) {
        slow.take().unwrap().1.send(()).unwrap();
    }
}

fn record_native(hwnd: isize, effect: i32) {
    let mut gate = HELD_NATIVE.lock().unwrap();
    if gate.as_ref().is_some_and(|g| (g.0, g.1) == (hwnd, effect)) {
        let (_, _, entered, release) = gate.take().unwrap();
        drop(gate);
        entered.send(()).unwrap();
        release.recv_timeout(WATCHDOG).unwrap();
    }
    WRITES.lock().unwrap().push((hwnd, effect, current().id()));
}

mod com {
    use super::*;
    pub(super) static EXPLORER_AVAILABLE: AtomicBool = AtomicBool::new(true);
    pub fn cloak_available() -> bool { EXPLORER_AVAILABLE.load(Ordering::SeqCst) }
    #[allow(non_snake_case)]
    pub fn SetCloak(hwnd: super::HWND, _kind: u32, flags: i32) {
        super::record_native(hwnd.0, flags);
    }
}
mod park {
    use super::*;
    use std::collections::HashMap;
    use std::sync::LazyLock;
PARK_TYPES
    type Origins = HashMap<isize, ParkState>;
    static PARKED: LazyLock<Lock<Origins>> = LazyLock::new(|| Lock(Mutex::default()));
    pub fn reserve_park(_: isize, _: bool) -> impl FnOnce() { || panic!("unexpected park") }
    pub fn seed(hwnd: isize, x: i32, y: i32) {
        let origin = Arc::new(Lock(Mutex::new(Some((x, y)))));
        PARKED.lock().insert(hwnd, ParkState { active: Some(Arc::clone(&origin)), recovery: Some(origin), restoring: None });
    }
    pub fn ledger_is_available() -> bool { PARKED.0.try_lock().is_ok() }
    fn save(_: &Origins) {} // The journal durability slice is out of scope.
UNPARK
}
mod border_manager {
    use super::*;
    pub static IMPLEMENTATION: Value<BorderImplementation> = Value(BorderImplementation::Other);
    pub fn hide_border(_: isize) {}
    pub fn show_border(hwnd: isize) {
        let mut target = ADMITTED.lock().unwrap();
        if target.as_ref().is_some_and(|(target, _)| *target == hwnd) {
            target.take().unwrap().1.send(()).unwrap();
        }
    }
}
struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
}
struct Value<T>(T);
impl<T: Copy> Value<T> { fn load(&self) -> T { self.0 } }
#[allow(dead_code)]
#[derive(Clone, Copy)]
enum HidingBehaviour { Hide, Minimize, Cloak }
static HIDING_BEHAVIOUR: Lock<HidingBehaviour> = Lock(Mutex::new(HidingBehaviour::Cloak));
static HIDDEN_HWNDS: Lock<Vec<isize>> = Lock(Mutex::new(Vec::new()));
#[derive(Clone, Copy)]
struct Window { hwnd: isize }
impl Window {
    fn title(self) -> Result<String> { Ok(String::new()) }
    fn exe(self) -> Result<String> { Ok(String::new()) }
    fn class(self) -> Result<String> { Ok(String::new()) }
    fn path(self) -> Result<String> { Ok(String::new()) }
    fn add_title_bar(self) -> Result<()> { Ok(()) }
    fn remove_accent(self) -> Result<()> { Ok(()) }
    fn opaque(self) -> Result<()> { Ok(()) }
WINDOW_METHODS
}

struct WindowsApi;
fn native_placement<F: FnOnce() -> Result<()>>(_: isize, _: (u32, u32), write: F) -> F { write }
type ShowCommand = i32;
#[allow(non_camel_case_types)]
type SHOW_WINDOW_CMD = ShowCommand;
#[allow(non_snake_case)]
unsafe fn ShowWindow(hwnd: HWND, command: ShowCommand) -> bool {
    record_native(hwnd.0, command);
    false
}
#[derive(Clone, Copy)]
enum WindowHandlingBehaviour { Sync }
static WINDOW_HANDLING_BEHAVIOUR: Value<WindowHandlingBehaviour> = Value(WindowHandlingBehaviour::Sync);
impl WindowsApi {
    fn window_thread_process_id(_: isize) -> (u32, u32) { (1, 1) }
    fn move_outer_origin_now(hwnd: isize, x: i32, y: i32, _: bool) -> Result<()> {
        assert_eq!(y, 77);
        record_native(hwnd, x);
        Ok(())
    }
    fn focus_follows_mouse() -> Result<bool> { Ok(true) }
    fn disable_focus_follows_mouse() -> Result<()> { DEACTIVATED.store(true, Ordering::SeqCst); Ok(()) }
VISIBILITY_API
PARK_RESERVATION
}

struct WindowManager(Vec<(Window, bool)>);
struct State;
impl From<&WindowManager> for State { fn from(_: &WindowManager) -> Self { Self } }
mod serde_json {
    pub fn to_string_pretty(_: &super::State) -> std::io::Result<String> { Ok("{}".to_string()) }
}
#[derive(Clone, Copy)]
#[allow(dead_code)]
enum BorderImplementation { Windows, Other }
mod transparency_manager { pub fn known_hwnds() -> Vec<isize> { vec![] } }
static NO_TITLEBAR: Lock<()> = Lock(Mutex::new(()));
static REGEX_IDENTIFIERS: Lock<()> = Lock(Mutex::new(()));
fn should_act(_: &str, _: &str, _: &str, _: &str, _: &(), _: &()) -> Option<()> { None }
static ANIMATION_ENABLED_PER_ANIMATION: Lock<Vec<()>> = Lock(Mutex::new(Vec::new()));
static ANIMATION_ENABLED_GLOBAL: AtomicBool = AtomicBool::new(true);
static DEACTIVATED: AtomicBool = AtomicBool::new(false);
static DATA_DIR: std::sync::LazyLock<PathBuf> = std::sync::LazyLock::new(|| {
    PathBuf::from(std::env::var_os("AETHER_QUIT_FIXTURE_DIR").unwrap())
});
static SUBSCRIPTION_SOCKETS: std::sync::LazyLock<Lock<std::collections::HashMap<(), PathBuf>>> =
    std::sync::LazyLock::new(|| Lock(Mutex::default()));
use std::net::Shutdown;
struct UnixStream;
impl UnixStream {
    fn connect(_: PathBuf) -> std::io::Result<Self> { Ok(Self) }
    fn shutdown(&self, _: Shutdown) -> std::io::Result<()> { Ok(()) }
}
mod shutdown_fixture {
use super::*;
use super::Lock as Mutex;
impl WindowManager {
    fn windows_for_restoration(&self) -> Vec<(Window, bool)> { self.0.clone() }
FINISH_SHUTDOWN
RESTORE_WINDOWS
}
}

const WATCHDOG: Duration = Duration::from_secs(5);

fn writes(hwnd: isize) -> Vec<(i32, ThreadId)> {
    WRITES.lock().unwrap().iter().filter(|w| w.0 == hwnd).map(|w| (w.1, w.2)).collect()
}

fn overlapping_intents(hwnd: isize, hide_first: bool, expected: [i32; 2]) {
    quit::reset_final_visibility_for_fixture();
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
    quit::reset_final_visibility_for_fixture();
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
