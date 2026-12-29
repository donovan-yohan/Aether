#!/usr/bin/env python3
"""Exercise the production quit and final window restoration without Win32."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


SRC = Path(os.environ.get("AETHER_FIXTURE_SOURCE", Path(__file__).resolve().parents[2])) / "aetherwm/komorebi/src"


def between(text, start, end):
    _, found, rest = text.partition(start)
    body, stop, _ = rest.partition(end)
    if not found or not stop:
        raise ValueError(f"Missing Rust source boundaries: {start!r}, {end!r}")
    return found + body


def main():
    args = sys.argv[1:]
    composed = "--composed-retirement" in args
    if composed:
        args.remove("--composed-retirement")
    window = (SRC / "window.rs").read_text()
    api = (SRC / "windows_api.rs").read_text()
    win_methods = between(window, "    pub(crate) fn restore_desktop_orphans(", "    pub fn minimize(")
    win_methods = win_methods.replace("    pub(crate) fn forget_desktop_hide(", "    #[allow(dead_code)]\n    pub(crate) fn forget_desktop_hide(")
    hide_ledger = between(window, "struct DesktopHide {", "pub static MINIMUM_WIDTH")
    hide_ledger = hide_ledger.replace("parking_lot::Mutex", "Lock").replace("Lock::new(HashMap::new())", "Lock(Mutex::default())")
    visibility = between(api, "    pub fn show_window(", "    pub fn minimize_window(")
    com = (SRC / "com/mod.rs").read_text()
    cloak_writer = between(com, "pub(crate) fn set_cloak_if(", "\n}") + "\n}"
    native_placement = between(api, "fn native_placement<T>(", "\nfn submit_placement(")
    park_reservation = between(api, "    pub(crate) fn reserve_park_placement(",
                               "    pub(crate) fn defer_modifier_repair(")
    park = (SRC / "park.rs").read_text()
    park_types = between(park, "pub(crate) type ParkOrigin =", "\nlazy_static! {")
    park_types = park_types.replace("Arc<Mutex<", "Arc<Lock<")
    unpark = between(park, "pub(crate) fn reserve_unpark_for_owner(", "/// A stack callback")
    main_source = (SRC / "main.rs").read_text()
    exit_tail = between(main_source, "        if WindowManager::finish_shutdown(", "\n    }")
    exit_tail = exit_tail.replace("std::process::exit", "exit_at_main_boundary") + " else { exit_at_main_boundary(-1); }"
    wm = (SRC / "window_manager.rs").read_text()
    finish = between(wm, "    pub fn finish_shutdown(", "    fn windows_to_rehide_after_quit(" if "fn windows_to_rehide_after_quit(" in wm else "    fn windows_for_restoration(")
    restore = between(wm, "    fn restore_windows(", "    #[tracing::instrument(skip(self))]")
    source = HARNESS.replace("DESKTOP_LEDGER", hide_ledger).replace("LANE_PATH", json.dumps(str(SRC / "placement_lane.rs"), ensure_ascii=False))
    focus_path = json.dumps(str(SRC / "desktop_foreground.rs"), ensure_ascii=False)
    source = source.replace("FOREGROUND_PATH", focus_path)
    source = source.replace("REVEAL_PATH", json.dumps(str(SRC / "desktop_reveal.rs"), ensure_ascii=False))
    source = source.replace("SETTLEMENT_PATH", json.dumps(str(SRC / "desktop_settlement.rs"), ensure_ascii=False))
    source = source.replace("QUIT_PATH", json.dumps(str(SRC / "quit.rs"), ensure_ascii=False))
    for placeholder, body in [("WINDOW_METHODS", win_methods), ("VISIBILITY_API", visibility),
                              ("PARK_RESERVATION", park_reservation), ("PARK_TYPES", park_types), ("NATIVE_PLACEMENT", native_placement),
                              ("UNPARK", unpark), ("CLOAK_WRITER", cloak_writer),
                              ("FINISH_SHUTDOWN", finish), ("RESTORE_WINDOWS", restore)]:
        assert source.count(placeholder) == 1, placeholder
        source = source.replace(placeholder, body)
    rustc = ["rustc"] if shutil.which("rustc") else ["rustup", "run", "stable", "rustc"]
    with tempfile.TemporaryDirectory(prefix="aether-quit-host-") as temp:
        harness = Path(temp) / "quit.rs"
        binary = Path(temp) / ("quit-host.exe" if os.name == "nt" else "quit-host")
        quit_fixture = Path(__file__).with_name("quit-fixture.rs").read_text()
        if "fn release_desktop_unmanaged(" not in window:
            # The new API-specific inverse control cannot compile on the old
            # source. Keep the old consumer RED in run-input-event-host.py.
            quit_fixture = quit_fixture.replace(
                "#[test]\nfn explicit_detach_releases_exact_inverse", "#[cfg(any())]\n#[test]\nfn explicit_detach_releases_exact_inverse")
        if "pub(crate) enum Phase" not in (SRC / "desktop_settlement.rs").read_text():
            quit_fixture = quit_fixture.replace("desktop_settlement::Phase::Hide, ", "")
        if composed:
            events = (SRC / "process_event.rs").read_text()
            launcher = (SRC / "hypr/launch_workspace.rs").read_text()
            pieces = {
                "COMPOSED_LISTENER": between(events, "fn run_event_loop(", "\nfn dispatch_event("),
                "COMPOSED_MESSAGE": between(launcher, "pub(crate) struct Retirement {", "\nfn retirement_channel("),
                "COMPOSED_RETIREMENT": between(launcher, "pub(crate) fn apply_retirement(", "\nfn retirement_destination("),
                "COMPOSED_WAKE": between(launcher, "fn retirement_wake_channel(", "\nfn filetime(")
                    .replace("pub(crate) fn wake_retirements()", "fn publish_retirement_wake()"),
            }
            for marker, body in pieces.items():
                token = f"/* {marker} */"
                assert quit_fixture.count(token) == 1, token
                quit_fixture = quit_fixture.replace(token, body)
        harness.write_text(source + quit_fixture.replace("MAIN_EXIT_TAIL!();", exit_tail), encoding="utf-8")
        env = os.environ | {"AETHER_QUIT_FIXTURE_DIR": temp}
        if composed:
            manifest = Path(temp) / "Cargo.toml"
            manifest.write_text(
                '[package]\nname="aether-quit-composed-host"\nversion="0.0.0"\nedition="2024"\n'
                '[lib]\npath="quit.rs"\n[dependencies]\ncrossbeam-channel="=0.5.15"\ncrossbeam-utils="=0.8.21"\n'
                '[lints.rust]\nunexpected_cfgs = { level = "warn", check-cfg = ["cfg(composed_retirement)"] }\n'
            )
            env |= {"RUSTFLAGS": "--cfg composed_retirement", "CARGO_TARGET_DIR": str(Path(temp) / "target")}
            return subprocess.run(["cargo", "test", "--offline", "--manifest-path", str(manifest),
                                   "--lib", "--", "--test-threads=1", "composed_retirement::", *args],
                                  env=env, timeout=50).returncode
        subprocess.run([*rustc, "--edition=2024", "-Dwarnings", "--test", str(harness),
                        "-o", str(binary)], check=True, timeout=30)
        return subprocess.run([str(binary), "--test-threads=1", *args], env=env, timeout=25).returncode


HARNESS = r'''
#[path = LANE_PATH]
mod placement_lane;
#[allow(dead_code)]
#[path = FOREGROUND_PATH]
mod desktop_foreground;
#[allow(dead_code)]
#[path = SETTLEMENT_PATH]
mod desktop_settlement;
#[allow(dead_code)]
#[path = REVEAL_PATH]
mod desktop_reveal;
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
mod eyre { pub(crate) use crate::{Report, Result, fixture_eyre as eyre}; }
extern crate self as tracing;
type Report = Box<dyn std::error::Error>;
type Result<T> = std::result::Result<T, Report>;
macro_rules! as_ptr { ($hwnd:expr) => { $hwnd }; }
macro_rules! debug { ($hwnd:ident, %$err:ident, $message:literal) => {{ let _ = ($hwnd, $err); }}; }
macro_rules! info { ($hwnd:ident, $message:literal) => {{ $crate::report_desktop_outcome($hwnd, $message); }}; ($($tokens:tt)*) => {}; }
macro_rules! fixture_warn {
    (hwnd = $hwnd:expr, $message:literal) => {{ let _ = $hwnd; }};
    (%$err:ident, $message:literal) => {{ let _ = $err; }};
    (hwnd = $hwnd:expr, %$err:ident, $message:literal) => {{ let _ = ($hwnd, $err); }};
    ($message:literal) => {};
}
macro_rules! error {
    ($hwnd:ident, $message:literal) => {{ $crate::note_exit_error($hwnd); $crate::report_desktop_outcome($hwnd, $message); }};
    ($message:literal $(, $arg:expr)* $(,)?) => {{ let _ = format_args!($message $(, $arg)*); }};
}
macro_rules! fixture_eyre { ($($message:tt)*) => { $crate::Report::from(format!($($message)*)) }; }
pub(crate) use {debug, error, fixture_warn as warn, info, fixture_eyre};

#[allow(non_snake_case)]
mod Win32 { pub mod UI { pub mod WindowsAndMessaging {
    pub const SW_HIDE: i32 = 0;
    pub const SW_MINIMIZE: i32 = 6;
    pub const SW_SHOWNOACTIVATE: i32 = 4;
    pub const SWP_HIDEWINDOW: u32 = 0x80;
    pub const SWP_NOACTIVATE: u32 = 0x10;
    pub const SWP_NOOWNERZORDER: u32 = 0x200;
    pub const SWP_NOZORDER: u32 = 0x4;
} } }

#[derive(Clone, Copy)]
struct HWND(isize);
static REPLACED_OWNER: Mutex<Option<isize>> = Mutex::new(None);
static REPLACE_AFTER_OWNER_READ: Mutex<Option<isize>> = Mutex::new(None);
static WRITES: Mutex<Vec<(isize, i32, ThreadId)>> = Mutex::new(Vec::new());
type Gate = (isize, i32, Sender<()>, Receiver<()>);
static HELD_NATIVE: Mutex<Option<Gate>> = Mutex::new(None);
static ADMITTED: Mutex<Option<(isize, Sender<()>)>> = Mutex::new(None);
static SLOW: Mutex<Option<(isize, Sender<()>)>> = Mutex::new(None);
static OUTCOMES: Mutex<Vec<(isize, &'static str)>> = Mutex::new(Vec::new());
static FOREGROUND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static VISIBILITY: std::sync::LazyLock<Mutex<HashMap<isize, bool>>> = std::sync::LazyLock::new(Mutex::default);
static MISS_EFFECT: Mutex<Option<isize>> = Mutex::new(None);
static ICONIC: Mutex<Option<isize>> = Mutex::new(None);
static CLOAKED: Mutex<Option<isize>> = Mutex::new(None);
static MISS_ORDINARY_HIDE: Mutex<Option<isize>> = Mutex::new(None);
fn report_desktop_outcome(hwnd: isize, message: &'static str) {
    OUTCOMES.lock().unwrap().push((hwnd, message));
}

fn note_exit_error(hwnd: isize) {
    let mut slow = SLOW.lock().unwrap();
    if slow.as_ref().is_some_and(|(target, _)| *target == hwnd) {
        slow.take().unwrap().1.send(()).unwrap();
    }
}

fn await_native_gate(hwnd: isize, effect: i32) {
    let mut gate = HELD_NATIVE.lock().unwrap();
    if gate.as_ref().is_some_and(|g| (g.0, g.1) == (hwnd, effect)) {
        let (_, _, entered, release) = gate.take().unwrap();
        drop(gate);
        entered.send(()).unwrap();
        release.recv_timeout(WATCHDOG).unwrap();
    }
}

fn record_native(hwnd: isize, effect: i32) {
    await_native_gate(hwnd, effect);
    WRITES.lock().unwrap().push((hwnd, effect, current().id()));
}

mod com {
    use super::*;
    pub(super) static EXPLORER_AVAILABLE: AtomicBool = AtomicBool::new(true);
    pub fn cloak_available() -> bool { EXPLORER_AVAILABLE.load(Ordering::SeqCst) }
    pub(super) const LOOKUP: i32 = -100;
    thread_local! { static COM_INIT: () = const { () }; }
    #[allow(non_upper_case_globals)]
    const CLSID_ImmersiveShell: () = ();
    const CLSCTX_ALL: () = ();
    struct IServiceProvider;
    trait OuterUnknown {}
    impl OuterUnknown for Option<()> {}
    #[allow(non_snake_case)]
    unsafe fn CoCreateInstance<Outer: OuterUnknown, Provider: From<IServiceProvider>>(_: &(), _: Outer, _: ()) -> Result<Provider> {
        if cloak_available() { Ok(IServiceProvider.into()) } else { Err("no shell".into()) }
    }
    struct Collection;
    fn get_iapplication_view_collection(_: &IServiceProvider) -> Option<Collection> { Some(Collection) }
    struct View(isize);
    impl Collection {
        unsafe fn get_view_for_hwnd(&self, hwnd: HWND, view: &mut Option<View>) -> Result<()> {
            await_native_gate(hwnd.0, LOOKUP);
            *view = Some(View(hwnd.0));
            Ok(())
        }
    }
    impl View {
        unsafe fn set_cloak(self, _kind: u32, flags: i32) -> Result<()> {
            record_native(self.0, flags);
            let mut cloaked = CLOAKED.lock().unwrap();
            if flags == 2 { *cloaked = Some(self.0); }
            else if *cloaked == Some(self.0) { *cloaked = None; }
            Ok(())
        }
    }
CLOAK_WRITER
}
mod park {
    use super::*;
    use std::collections::HashMap;
    use std::result::Result;
    use std::sync::LazyLock;
PARK_TYPES
    type Origins = HashMap<isize, ParkState>;
    static PARKED: LazyLock<Lock<Origins>> = LazyLock::new(|| Lock(Mutex::default()));
    pub fn reserve_park_owned(_: isize, _: Option<(u32, u32)>, _: bool) -> impl FnOnce() { || panic!("unexpected park") }
    pub fn retire_replaced_park(_: isize) {}
    pub fn has_park_for_owner(_: isize, _: (u32, u32)) -> bool { panic!("unexpected tile park lookup") }
    pub fn reserve_park_for_current(_: isize, _: Option<(u32, u32)>, _: bool, _: bool) -> Option<impl FnOnce()> {
        Some(|| panic!("unexpected tile park"))
    }
    pub fn seed(hwnd: isize, x: i32, y: i32) {
        let origin = Arc::new(Lock(Mutex::new(Some((x, y)))));
        PARKED.lock().insert(hwnd, ParkState { owner: Some(WindowsApi::window_thread_process_id(hwnd)), active: Some(Arc::clone(&origin)), recovery: Some(origin), restoring: None });
    }
    pub fn ledger_is_available() -> bool { PARKED.0.try_lock().is_ok() }
    #[allow(dead_code)]
    pub fn is_physically_parked(_: isize) -> bool { panic!("unexpected park readback") }
    fn save() {} // The journal durability slice is out of scope.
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
use std::collections::HashMap;
DESKTOP_LEDGER
#[derive(Debug, Clone, Copy)]
struct Window { hwnd: isize }
#[allow(dead_code)]
impl Window {
    fn from(hwnd: isize) -> Self { Self { hwnd } }
    fn is_window(self) -> bool { self.hwnd != 0 }
    fn title(self) -> Result<String> { Ok(String::new()) }
    fn exe(self) -> Result<String> { Ok(String::new()) }
    fn class(self) -> Result<String> { Ok(String::new()) }
    fn path(self) -> Result<String> { Ok(String::new()) }
    fn is_visible(self) -> bool { WindowsApi::is_window_visible(self.hwnd) }
    fn is_miminized(self) -> bool { false }
    fn is_cloaked(self) -> Result<bool> { Ok(*CLOAKED.lock().unwrap() == Some(self.hwnd)) }
    fn add_title_bar(self) -> Result<()> { Ok(()) }
    fn remove_accent(self) -> Result<()> { Ok(()) }
    fn opaque(self) -> Result<()> { Ok(()) }
WINDOW_METHODS
}

struct WindowsApi;
type WindowOwner = (u32, u32);
static OWNER_SCRIPT: Mutex<Option<(isize, std::collections::VecDeque<WindowOwner>)>> = Mutex::new(None);
static FAIL_WRITE: Mutex<Option<(isize, i32)>> = Mutex::new(None);
fn script_owners(hwnd: isize, owners: &[WindowOwner]) {
    *OWNER_SCRIPT.lock().unwrap() = Some((hwnd, owners.iter().copied().collect()));
}
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
struct DPI_AWARENESS_CONTEXT(*mut std::ffi::c_void);
#[allow(non_snake_case)]
unsafe fn GetThreadDpiAwarenessContext() -> DPI_AWARENESS_CONTEXT { DPI_AWARENESS_CONTEXT(std::ptr::null_mut()) }
#[allow(non_snake_case)]
unsafe fn SetThreadDpiAwarenessContext(dpi: DPI_AWARENESS_CONTEXT) -> DPI_AWARENESS_CONTEXT { dpi }
NATIVE_PLACEMENT
const SWP_SHOWWINDOW: u32 = 0x40;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOSIZE: u32 = 0x1;
struct Native(bool);
impl Native { fn process(self) -> Result<()> { if self.0 { Ok(()) } else { Err("fixture native failure".into()) } } }
#[allow(non_snake_case)]
unsafe fn SetWindowPos(hwnd: HWND, after: Option<HWND>, x: i32, y: i32, w: i32, h: i32, flags: u32) -> Native {
    use Win32::UI::WindowsAndMessaging::*;
    let visibility = flags & (SWP_HIDEWINDOW | SWP_SHOWWINDOW);
    assert!(after.is_none());
    assert_eq!((x, y, w, h), (0, 0, 0, 0));
    assert_eq!(flags, visibility | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER);
    assert!(matches!(visibility, SWP_SHOWWINDOW | SWP_HIDEWINDOW));
    if visibility == SWP_HIDEWINDOW && matches!(hwnd.0, 341 | 342) {
        assert_eq!(FOREGROUND.swap(hwnd.0 + 1, Ordering::SeqCst), hwnd.0);
        desktop_foreground::observe_app(hwnd.0 + 1);
    }
    record_native(hwnd.0, visibility as i32);
    let mut fault = FAIL_WRITE.lock().unwrap();
    let failed = *fault == Some((hwnd.0, visibility as i32));
    if failed { fault.take(); }
    let mut miss = MISS_EFFECT.lock().unwrap();
    if visibility == SWP_SHOWWINDOW && *miss == Some(hwnd.0) {
        miss.take();
    } else if !failed {
        VISIBILITY.lock().unwrap().insert(hwnd.0, visibility == SWP_SHOWWINDOW);
    }
    Native(!failed)
}
type ShowCommand = i32;
#[allow(non_camel_case_types)]
type SHOW_WINDOW_CMD = ShowCommand;
#[allow(non_snake_case)]
unsafe fn ShowWindow(hwnd: HWND, command: ShowCommand) -> bool {
    record_native(hwnd.0, command);
    match command {
        0 => {
            let mut miss = MISS_ORDINARY_HIDE.lock().unwrap();
            if *miss == Some(hwnd.0) { *miss = None; }
            else { VISIBILITY.lock().unwrap().insert(hwnd.0, false); }
        }
        4 => { VISIBILITY.lock().unwrap().insert(hwnd.0, true); }
        6 => { *ICONIC.lock().unwrap() = Some(hwnd.0); }
        _ => {}
    }
    false
}
#[derive(Clone, Copy)]
enum WindowHandlingBehaviour { Sync }
static WINDOW_HANDLING_BEHAVIOUR: Value<WindowHandlingBehaviour> = Value(WindowHandlingBehaviour::Sync);
impl WindowsApi {
    fn is_window_visible(hwnd: isize) -> bool { *VISIBILITY.lock().unwrap().get(&hwnd).unwrap_or(&true) }
    fn is_iconic(hwnd: isize) -> bool { *ICONIC.lock().unwrap() == Some(hwnd) }
    fn window_thread_process_id(hwnd: isize) -> WindowOwner {
        let mut owners = OWNER_SCRIPT.lock().unwrap();
        if let Some((target, sequence)) = owners.as_mut() && *target == hwnd {
            let value = *sequence.front().unwrap();
            if sequence.len() > 1 { sequence.pop_front(); }
            return value;
        }
        let mut replaced = REPLACED_OWNER.lock().unwrap();
        let mut after_read = REPLACE_AFTER_OWNER_READ.lock().unwrap();
        let owner = if *replaced == Some(hwnd) { (2, 2) } else { (1, 1) };
        if *after_read == Some(hwnd) {
            *replaced = after_read.take();
        }
        owner
    }
    fn move_outer_origin_now(hwnd: isize, x: i32, y: i32, _: bool) -> Result<()> {
        assert_eq!(y, 77);
        record_native(hwnd, x);
        Ok(())
    }
    fn foreground_window() -> Result<isize> { Ok(FOREGROUND.load(Ordering::SeqCst)) }
    fn focus_follows_mouse() -> Result<bool> { Ok(true) }
    fn disable_focus_follows_mouse() -> Result<()> { DEACTIVATED.store(true, Ordering::SeqCst); Ok(()) }
VISIBILITY_API
PARK_RESERVATION
}

#[derive(Default)]
struct WindowManager {
    windows: Vec<(Window, bool)>,
    #[cfg(composed_retirement)]
    follow_ups: composed_retirement::NativeOnly,
}
impl WindowManager {
    fn new(windows: Vec<(Window, bool)>) -> Self { Self { windows, ..Self::default() } }
    fn desktop_foreground_app(hwnd: isize) -> bool { hwnd != 0 }
}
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
    #[allow(dead_code)]
    fn clear_desktop_reveal(&mut self) {}
    fn windows_for_restoration(&self) -> Vec<(Window, bool)> { self.windows.clone() }
    #[allow(dead_code)]
    fn windows_to_rehide_after_quit(&self) -> std::collections::HashSet<isize> {
        self.windows.iter().filter_map(|(window, _)| (window.hwnd != 934).then_some(window.hwnd)).collect()
    }
FINISH_SHUTDOWN
RESTORE_WINDOWS
}
}

const WATCHDOG: Duration = Duration::from_secs(5);

// Separate launcher hooks exercise real job/creation settlement in the launcher policy
// fixture. This stand-in checks where the main exit tail calls that settlement boundary.
static LAUNCH_DRAIN_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LAUNCH_DRAIN: Lock<Option<(Sender<()>, Receiver<()>)>> = Lock(Mutex::new(None));
mod hypr {
    pub mod sunset { pub fn restore() {} }
    pub mod launch_workspace {
        #[cfg(not(composed_retirement))]
        pub fn wake_retirements() {}
        #[cfg(composed_retirement)]
        pub(crate) use crate::composed_retirement::{Retirement, apply_retirement, wake_retirements};
    }
}
mod komorebi {
    pub mod hypr {
        pub fn settle_launcher_creation_for_quit() {
            crate::LAUNCH_DRAIN_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let held = crate::LAUNCH_DRAIN.lock().take();
            if let Some((entered, resume)) = held {
                entered.send(()).unwrap();
                resume.recv_timeout(crate::WATCHDOG).unwrap();
            }
        }
    }
}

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