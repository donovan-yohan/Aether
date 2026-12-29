#!/usr/bin/env python3
"""Exercise the real cloak and named-special foreground paths without Win32."""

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
    special = (SRC / "hypr/special.rs").read_text()
    win_methods = between(window, "    fn desktop_hide_for_reassert(", "    pub fn minimize(")
    win_methods = win_methods.replace("    pub(crate) fn forget_desktop_hide(", "    #[allow(dead_code)]\n    pub(crate) fn forget_desktop_hide(")
    hide_ledger = between(window, "struct DesktopHide {", "pub static MINIMUM_WIDTH")
    hide_ledger = hide_ledger.replace("parking_lot::Mutex", "Lock").replace("Lock::new(HashMap::new())", "Lock(Mutex::default())")
    visibility_api = between(api, "    pub(crate) fn reserve_show_window(", "    pub fn minimize_window(")
    # show_window (the ordinary wrapper's caller) is outside this span.
    visibility_api = "    #[allow(dead_code)]\n" + visibility_api
    submission = between(api, "\nfn submit_placement(", "\nimpl WindowsApi {")
    placement_api = between(api, "    pub fn position_window(", "    pub(crate) fn position_window_when_changed(")
    placement_api += between(api, "    pub(crate) fn finish_direct_placement(", "    /// Nonblocking admission.")
    placement_api += between(api, "    pub fn raise_and_focus_window(", "    #[allow(dead_code)]\n    pub fn top_window()")
    named_special = between(special, "#[derive(Default)]\nstruct Special", "// ---------------------------------------------------------------- the infinite canvas")
    canvas = between(special, "static SLIDE_GEN:", "/// slides windows by the focused monitor")
    canvas += between(special, '\npub fn canvas_push(', '\n/// `canvas`:')
    canvas += between(special, 'fn canvas_release(', '/// at start: windows still marked')
    # Rust source accepts UTF-8 directly, not JSON's \uNNNN Unicode escapes.
    lane_path = json.dumps(str(SRC / "placement_lane.rs"), ensure_ascii=False)
    source = HARNESS.replace("LANE_PATH", lane_path)
    focus_path = json.dumps(str(SRC / "desktop_foreground.rs"), ensure_ascii=False)
    source = source.replace("FOREGROUND_PATH", focus_path)
    source = source.replace("REVEAL_PATH", json.dumps(str(SRC / "desktop_reveal.rs"), ensure_ascii=False))
    source = source.replace("SETTLEMENT_PATH", json.dumps(str(SRC / "desktop_settlement.rs"), ensure_ascii=False))
    source = source.replace("QUIT_PATH", json.dumps(str(SRC / "quit.rs"), ensure_ascii=False))
    source = source.replace("DESKTOP_LEDGER", hide_ledger)
    source = source.replace("WINDOW_METHODS", win_methods).replace("VISIBILITY_API", visibility_api)
    source = source.replace("PLACEMENT_SUBMISSION", submission)
    source = source.replace("PLACEMENT_API", placement_api).replace("NAMED_SPECIAL", named_special)
    source = source.replace("CANVAS_PRODUCERS", canvas)
    rustc = ["rustc"] if shutil.which("rustc") else ["rustup", "run", "stable", "rustc"]
    with tempfile.TemporaryDirectory(prefix="aether-cloak-host-") as temp:
        harness = Path(temp) / "cloak.rs"
        binary = Path(temp) / ("cloak-host.exe" if os.name == "nt" else "cloak-host")
        harness.write_text(source, encoding="utf-8")
        subprocess.run([*rustc, "--edition=2024", "-Dwarnings", "--test", str(harness),
                        "-o", str(binary)], check=True, timeout=30)
        return subprocess.run([str(binary), "--test-threads=1"], timeout=15).returncode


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

use std::cell::Cell;
use std::sync::atomic::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex, mpsc::channel};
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
macro_rules! info { ($($args:tt)*) => {{ let _ = format_args!($($args)*); }}; }
macro_rules! fixture_warn {
    (hwnd = $hwnd:expr, %$err:ident, $message:literal) => {{ let _ = ($hwnd, $err); }};
    (hwnd = $hwnd:expr, $message:literal) => {{ let _ = $hwnd; }};
}
pub(crate) use {debug, info, fixture_warn as warn};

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

struct HWND(isize);
static WRITES: Mutex<Vec<(isize, i32, ThreadId)>> = Mutex::new(Vec::new());
type LayoutGate = (isize, Sender<()>, Receiver<()>);
static LAYOUT_GATE: Mutex<Option<LayoutGate>> = Mutex::new(None);
const LAYOUT: i32 = 3;
const FOCUS: i32 = 4;
const RAISE_SHOW: i32 = 5;
thread_local! {
    static DESKTOP_FALLBACK: Cell<Option<(isize, bool)>> = const { Cell::new(None) };
}
fn record(hwnd: isize, action: i32) {
    WRITES.lock().unwrap().push((hwnd, action, current().id()));
}
mod com {
    pub fn cloak_available() -> bool { true }
    #[allow(dead_code)]
    pub fn set_cloak_if(hwnd: super::HWND, kind: u32, flags: i32, owned: impl FnOnce() -> bool) {
        if owned() { SetCloak(hwnd, kind, flags); }
    }
    #[allow(non_snake_case)]
    pub fn SetCloak(hwnd: super::HWND, _kind: u32, flags: i32) {
        super::record(hwnd.0, flags);
    }
}
// On the predecessor the Window methods call this directly.
#[allow(unused_imports)]
use com::SetCloak;
mod park {
    #[allow(dead_code)]
    pub fn reserve_unpark(_: isize, _: bool) -> Option<impl FnOnce()> { None::<fn()> }
    #[allow(dead_code)]
    pub fn reserve_unpark_for_owner(_: isize, _: bool, _: Option<(u32, u32)>) -> std::result::Result<Option<impl FnOnce()>, ()> { Ok(None::<fn()>) }
    pub fn reserve_park_owned(_: isize, _: Option<(u32, u32)>, _: bool) -> impl FnOnce() { || panic!("unexpected park") }
    pub fn retire_replaced_park(_: isize) {}
    pub fn has_park_for_owner(_: isize, _: (u32, u32)) -> bool { panic!("unexpected tile park lookup") }
    pub fn reserve_park_for_current(_: isize, _: Option<(u32, u32)>, _: bool, _: bool) -> Option<impl FnOnce()> {
        Some(|| panic!("unexpected tile park"))
    }
}
mod border_manager {
    pub fn hide_border(_: isize) {}
    pub fn show_border(_: isize) {}
}
struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    fn new(value: T) -> Self { Self(Mutex::new(value)) }
    fn lock(&self) -> std::sync::MutexGuard<'_, T> {
        // parking_lot's lock does not poison when a regression assertion panics.
        self.0.lock().unwrap_or_else(|err| err.into_inner())
    }
    fn is_unlocked(&self) -> bool {
        !matches!(self.0.try_lock(), Err(std::sync::TryLockError::WouldBlock))
    }
}
#[allow(dead_code)]
#[derive(Clone, Copy)]
enum HidingBehaviour { Hide, Minimize, Cloak }
static HIDING_BEHAVIOUR: Lock<HidingBehaviour> = Lock(Mutex::new(HidingBehaviour::Cloak));
static HIDDEN_HWNDS: Lock<Vec<isize>> = Lock(Mutex::new(Vec::new()));
use std::collections::HashMap;
DESKTOP_LEDGER
#[derive(Debug, Clone, Copy)]
struct Window { hwnd: isize }
impl From<isize> for Window { fn from(hwnd: isize) -> Self { Self { hwnd } } }
#[allow(dead_code)] // The quit-specific caller is exercised in quit-host.py.
impl Window {
    #[allow(dead_code)]
    fn hwnd(&self) -> HWND { HWND(self.hwnd) }
    #[allow(dead_code)]
    fn is_window(&self) -> bool { self.hwnd != 0 }
    #[allow(dead_code)]
    fn is_visible(&self) -> bool { true }
    #[allow(dead_code)]
    fn is_miminized(&self) -> bool { false }
    #[allow(dead_code)]
    fn is_cloaked(&self) -> Result<bool> { Ok(false) }
WINDOW_METHODS
}

struct WindowsApi;
struct WindowPlacementAnimation { owner: (u32, u32), ticket: placement_lane::Animation }
static VISIBILITY: LazyLock<Mutex<HashMap<isize, bool>>> = LazyLock::new(Mutex::default);
fn native_placement<T, F: FnOnce() -> Result<T> + Send + 'static>(_: isize, _: (u32, u32), write: F) -> F { write }
PLACEMENT_SUBMISSION
impl WindowsApi {
    fn is_window_visible(hwnd: isize) -> bool { *VISIBILITY.lock().unwrap().get(&hwnd).unwrap_or(&true) }
    fn is_iconic(_: isize) -> bool { false }
    fn window_thread_process_id(_: isize) -> (u32, u32) { (1, 1) }
    fn foreground_window() -> Result<isize> { Ok(FOREGROUND.with(Cell::get)) }
    fn is_window(hwnd: isize) -> bool { hwnd != 0 }
    fn position_window_now(hwnd: isize, rect: &Rect, top: bool) -> Result<()> {
        assert!(top);
        assert!(rect.top > 0 && rect.left > 0 && rect.right > 0 && rect.bottom > 0);
        assert!(named_special::is_unlocked(), "special lock held during layout");
        assert!(TEST_WM.is_unlocked(), "WM lock held during layout");
        record(hwnd, LAYOUT);
        let gate = {
            let mut gate = LAYOUT_GATE.lock().unwrap();
            if gate.as_ref().is_some_and(|(target, ..)| *target == hwnd) { gate.take() } else { None }
        };
        if let Some((_, entered, unblock)) = gate {
            entered.send(()).unwrap();
            unblock.recv_timeout(WATCHDOG).unwrap();
        }
        Ok(())
    }
    fn layout_then_maximize(hwnd: isize, layout: &Rect, top: bool, maximize: bool) -> Result<()> {
        assert!(!maximize);
        Self::position_window_now(hwnd, layout, top)
    }
VISIBILITY_API
PLACEMENT_API
}

// The WM here has a work area and no ordinary tiled windows.
#[derive(Clone, Copy)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
mod ipc { pub fn broadcast_events(_: &[String]) {} }
struct Monitor { name: String, work_area_size: Rect }
struct WindowManager(Monitor);
struct Workspace;
impl Workspace {
    fn contains_window(&self, _: isize) -> bool { false }
    fn remove_window(&mut self, _: isize) -> Result<()> { unreachable!() }
}
impl WindowManager {
    fn desktop_foreground_app(hwnd: isize) -> bool { hwnd != 0 }
    fn focused_monitor_idx(&self) -> usize { 0 }
    fn monitors(&self) -> &[Monitor] { std::slice::from_ref(&self.0) }
    fn focused_monitor(&self) -> Option<&Monitor> { Some(&self.0) }
    fn focused_workspace(&self) -> Result<&Workspace> { Err(()) }
    fn focused_workspace_mut(&mut self) -> Result<&mut Workspace> { unreachable!() }
    fn update_focused_workspace(&mut self, _: bool, _: bool) -> Result<()> { unreachable!() }
}
static TEST_WM: LazyLock<Arc<Lock<WindowManager>>> = LazyLock::new(|| Arc::new(Lock::new(
    WindowManager(Monitor { name: "fixture".into(), work_area_size: Rect { left: 0, top: 0, right: 1000, bottom: 800 } })
)));
thread_local! { static FOREGROUND: Cell<isize> = const { Cell::new(0) }; }
enum WindowManagerEvent { Manage(Window) }
mod winevent_listener {
    pub(super) fn event_tx() -> EventTx { EventTx }
    pub(super) struct EventTx;
    impl EventTx {
        pub(super) fn send(&self, super::WindowManagerEvent::Manage(window): super::WindowManagerEvent) -> super::Result<()> {
            assert_ne!(window.hwnd, 0);
            Ok(())
        }
    }
}

#[allow(dead_code)]
enum WindowHandlingBehaviour { Sync, Async }
struct Handling;
impl Handling { fn load(&self) -> WindowHandlingBehaviour { WindowHandlingBehaviour::Async } }
static WINDOW_HANDLING_BEHAVIOUR: Handling = Handling;
#[allow(non_camel_case_types)]
type SHOW_WINDOW_CMD = i32;
#[allow(non_snake_case)]
unsafe fn ShowWindow(_: HWND, _: SHOW_WINDOW_CMD) -> bool { panic!("unexpected ShowWindow") }

#[allow(non_snake_case)]
mod win32 {
    use super::*;
    #[derive(Default)]
    pub(super) struct INPUT { pub r#type: u32, pub padding: u32 }
    pub(super) const INPUT_MOUSE: u32 = 0;
    pub(super) const HWND_TOP: HWND = HWND(0);
    pub(super) const SWP_NOMOVE: u32 = 1;
    pub(super) const SWP_NOSIZE: u32 = 2;
    pub(super) const SWP_SHOWWINDOW: u32 = 0x40;
    pub(super) const SWP_ASYNCWINDOWPOS: u32 = 8;
    pub(super) unsafe fn SendInput(inputs: &[INPUT], _: i32) { assert_eq!(inputs[0].r#type + inputs[0].padding, 0); }
    pub(super) unsafe fn SetWindowPos(hwnd: HWND, after: Option<HWND>, x: i32, y: i32, w: i32, h: i32, flags: u32) -> Native {
        use Win32::UI::WindowsAndMessaging::*;
        if flags & SWP_NOACTIVATE != 0 {
            let visibility = flags & (SWP_HIDEWINDOW | SWP_SHOWWINDOW);
            assert!(after.is_none());
            assert_eq!((x, y, w, h), (0, 0, 0, 0));
            assert_eq!(flags, visibility | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER);
            assert!(matches!(visibility, SWP_SHOWWINDOW | SWP_HIDEWINDOW));
            assert!(HIDDEN_HWNDS.is_unlocked());
            record(hwnd.0, visibility as i32);
            VISIBILITY.lock().unwrap().insert(hwnd.0, visibility == SWP_SHOWWINDOW);
            if visibility == SWP_HIDEWINDOW
                && let Some((after, delivered_during_write)) = DESKTOP_FALLBACK.take()
            {
                assert_eq!(FOREGROUND.get(), hwnd.0);
                FOREGROUND.set(after);
                if delivered_during_write { desktop_foreground::observe_app(after); }
            }
        } else {
            record(hwnd.0, RAISE_SHOW);
        }
        Native
    }
    pub(super) unsafe fn SetForegroundWindow(hwnd: HWND) -> Native {
        assert!(named_special::is_unlocked(), "special lock held during focus");
        assert!(TEST_WM.is_unlocked(), "WM lock held during focus");
        record(hwnd.0, FOCUS);
        Native
    }
    pub(super) struct Native;
    impl Native {
        pub(super) fn process(self) -> Result<()> { Ok(()) }
        pub(super) fn ok(self) -> Self { self }
    }
}
use win32::*;

mod named_special {
    use super::*;
    use super::Lock as Mutex;
    #[allow(unused_imports)]
    use std::sync::Weak;
NAMED_SPECIAL
    struct Canvas { hwnds: Vec<isize>, shown: bool }
    static CANVAS: LazyLock<Mutex<Canvas>> = LazyLock::new(|| Mutex::new(Canvas { hwnds: vec![], shown: false }));
    fn mark(_: isize, _: bool) {}
    fn ensure_desk(_: &mut Canvas) {}
CANVAS_PRODUCERS
    pub(super) fn is_unlocked() -> bool { SPECIALS.is_unlocked() }
    pub(super) fn check_shown(name: &str) {
        let area = focused_work_area(&TEST_WM).unwrap();
        assert_eq!((area.right, area.bottom), (1000, 800));
        assert!(workspaces().contains(&(special_id(name), format!("special:{name}"), 1, 0)));
        assert!(shown_on(1).is_none());
    }

    // Keep the actual push/release producers, with deterministic ownership at
    // the point where the real slide has recorded a home but has not settled.
    pub(super) fn seed_slide(hwnd: isize, already_owned: bool) -> u64 {
        use std::sync::atomic::Ordering::SeqCst;
        let mut canvas = CANVAS.lock();
        canvas.shown = false;
        if already_owned {
            canvas.hwnds.push(hwnd);
            SPECIAL_HWNDS.lock().insert(hwnd);
        }
        let generation = SLIDE_GEN.fetch_add(1, SeqCst) + 1;
        SLIDE_HOME.lock().insert(hwnd, (Rect { left: 123, top: 456, right: 80, bottom: 60 }, generation));
        generation
    }

    pub(super) fn home(hwnd: isize) -> Option<(i32, i32, u64)> {
        SLIDE_HOME.lock().get(&hwnd).map(|(rect, generation)| (rect.left, rect.top, *generation))
    }
}
use named_special::{canvas_push, home, is_special, move_active, release, seed_slide, snapshot, toggle};
mod hypr {
    pub(crate) mod special {
        pub(crate) use crate::named_special::ordinary_focus_requested;
    }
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
fn exact_native_visibility_turn_accounts_for_early_and_delayed_focus_fallback() {
    let id = std::num::NonZeroU64::new(4000).unwrap();
    let app = 112;
    let peer = 130;
    for early in [true, false] {
        FOREGROUND.set(app);
        desktop_foreground::start(id, Some(app));
        DESKTOP_FALLBACK.set(Some((peer, early)));
        let (completed, done) = channel();
        let owner = WindowsApi::window_thread_process_id(app);
        WindowsApi::reserve_desktop_visibility(app, owner, false, true, Some(id), None, move |ok| {
            completed.send(ok).unwrap();
        })();
        assert_eq!(done.try_recv().unwrap(), desktop_settlement::Visibility::Applied);
        if !early { desktop_foreground::observe_app(peer); }
        assert_eq!(desktop_foreground::accepts(id, Some(peer)), Some(true));
        assert!(desktop_foreground::suppress_model_follow(id, peer));
        desktop_foreground::observe_app(peer + 1);
        desktop_foreground::observe_app(peer);
        assert_eq!(desktop_foreground::accepts(id, Some(peer)), Some(false));
        desktop_foreground::retire(id);
    }
    assert_eq!(actions(app), [0x80, 0x80]);
    assert!(actions(peer).is_empty());
}

#[test]
fn desktop_visibility_survives_navigation_and_restores_behind_pending_hide() {
    let app = Window { hwnd: 110 };
    let other = Window { hwnd: 111 };
    let held = while_busy(app.hwnd, || {
        app.hide_for_desktop(None, None);
        assert!(app.desktop_hide_for_reassert().is_some());
        // Ordinary navigation must not convert this to a different backend.
        app.hide();
        assert!(app.desktop_hide_for_reassert().is_some());
        app.restore();
        assert!(app.desktop_hide_for_reassert().is_none());
        other.restore_for_desktop(None); // Not owned by the reveal.
    });
    assert!(held.is_empty());
    assert_eq!(actions(app.hwnd), [0x80, 0x80, 0x40]);
    assert!(!app.has_desktop_visibility());
    assert!(actions(other.hwnd).is_empty());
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

static NAMED_TEST: Mutex<()> = Mutex::new(());

fn move_to(hwnd: isize, name: &str, silent: bool) {
    FOREGROUND.with(|fg| fg.set(hwnd));
    move_active(&TEST_WM, name, silent);
    assert!(is_special(hwnd));
}

fn while_busy(hwnd: isize, produce: impl FnOnce()) -> Vec<(i32, ThreadId)> {
    let (entered, entry) = channel();
    let (unblock, blocked) = channel();
    placement_lane::dispatch(hwnd, false, None, move || {
        entered.send(()).unwrap();
        let _ = blocked.recv_timeout(WATCHDOG);
    }, |_| {});
    entry.recv_timeout(WATCHDOG).unwrap();
    produce();
    let held = writes(hwnd);
    unblock.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    held
}

fn actions(hwnd: isize) -> Vec<i32> {
    writes(hwnd).into_iter().map(|(action, _)| action).collect()
}

#[test]
fn named_show_focuses_only_after_busy_restore_and_layout() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let hwnd = 201;
    move_to(hwnd, "busy", true);
    let held = while_busy(hwnd, || toggle(&TEST_WM, "busy"));
    named_special::check_shown("busy");
    assert_eq!(actions(hwnd), [2, 0, LAYOUT, FOCUS], "writes while held: {held:?}");
    assert_eq!(held, [(2, current().id())]);
    assert_ne!(writes(hwnd).last().unwrap().1, current().id());
}

#[test]
fn newer_ordinary_focus_keeps_foreground_after_queued_named_layout() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let scratchpad = 215;
    let tile = 216;
    move_to(scratchpad, "keep tiled focus", true);
    while_busy(scratchpad, || {
        toggle(&TEST_WM, "keep tiled focus");
        WindowsApi::raise_and_focus_window(tile).unwrap();
        assert_eq!(actions(tile), [RAISE_SHOW, FOCUS]);
    });
    assert_eq!(actions(scratchpad), [2, 0, LAYOUT]);
    toggle(&TEST_WM, "keep tiled focus");
    toggle(&TEST_WM, "keep tiled focus");
    assert_eq!(actions(scratchpad), [2, 0, LAYOUT, 2, 0, LAYOUT, FOCUS]);
}

#[test]
fn named_hide_retires_queued_focus() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let hwnd = 202;
    move_to(hwnd, "hide", true);
    while_busy(hwnd, || {
        toggle(&TEST_WM, "hide");
        toggle(&TEST_WM, "hide");
    });
    assert_eq!(actions(hwnd), [2, 0, LAYOUT, 2]);
}

#[test]
fn hide_during_final_layout_prevents_the_foreground_attempt() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let hwnd = 213;
    move_to(hwnd, "hide during layout", true);
    let (entered, entry) = channel();
    let (unblock, blocked) = channel();
    *LAYOUT_GATE.lock().unwrap() = Some((hwnd, entered, blocked));
    let show = std::thread::spawn(|| toggle(&TEST_WM, "hide during layout"));
    entry.recv_timeout(WATCHDOG).unwrap();
    toggle(&TEST_WM, "hide during layout");
    unblock.send(()).unwrap();
    show.join().unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert_eq!(actions(hwnd), [2, 0, LAYOUT, 2]);
}

#[test]
fn named_move_retires_queued_focus() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let hwnd = 203;
    move_to(hwnd, "old", true);
    while_busy(hwnd, || {
        toggle(&TEST_WM, "old");
        move_to(hwnd, "new", true);
    });
    let state = snapshot();
    assert!(state.contains(&("old".into(), vec![], true)));
    assert!(state.contains(&("new".into(), vec![hwnd], false)));
    assert_eq!(actions(hwnd), [2, 0, LAYOUT, 2]);
}

#[test]
fn release_to_tiling_retires_queued_named_focus() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let hwnd = 214;
    move_to(hwnd, "release to tiling", true);
    while_busy(hwnd, || {
        toggle(&TEST_WM, "release to tiling");
        assert!(release(hwnd));
    });
    assert!(!is_special(hwnd));
    assert_eq!(actions(hwnd), [2, 0, LAYOUT]);
}

#[test]
fn named_hide_and_reshow_activates_only_the_new_placement() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let hwnd = 204;
    move_to(hwnd, "reshow", true);
    while_busy(hwnd, || {
        toggle(&TEST_WM, "reshow");
        toggle(&TEST_WM, "reshow");
        toggle(&TEST_WM, "reshow");
    });
    assert_eq!(actions(hwnd), [2, 0, LAYOUT, 2, 0, LAYOUT, FOCUS]);
}

#[test]
fn named_idle_show_keeps_caller_thread_activation_and_last_window_selection() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    move_to(205, "idle", true);
    move_to(206, "idle", true);
    toggle(&TEST_WM, "idle");
    let caller = current().id();
    assert_eq!(writes(205), [(2, caller), (0, caller), (LAYOUT, caller)]);
    let activated = writes(206).into_iter().filter(|&(action, _)| action != RAISE_SHOW).collect::<Vec<_>>();
    assert_eq!(activated, [(2, caller), (0, caller), (LAYOUT, caller), (FOCUS, caller)]);
    assert!(release(206));
}

#[test]
fn newer_named_show_on_another_hwnd_retires_queued_focus() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    move_to(207, "older focus", true);
    move_to(208, "newer focus", true);
    while_busy(207, || {
        toggle(&TEST_WM, "older focus");
        toggle(&TEST_WM, "newer focus");
    });
    assert_eq!(actions(207), [2, 0, LAYOUT]);
    assert_eq!(actions(208), [2, 0, LAYOUT, FOCUS]);
}

#[test]
fn ordinary_focus_keeps_raise_show() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    WindowsApi::raise_and_focus_window(209).unwrap();
    assert_eq!(actions(209), [RAISE_SHOW, FOCUS]);
}

#[test]
fn canvas_repush_keeps_the_active_outbound_slide_home_until_release() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let hwnd = 210;
    let generation = seed_slide(hwnd, true);
    FOREGROUND.with(|fg| fg.set(hwnd));
    canvas_push(&TEST_WM);
    assert_eq!(home(hwnd), Some((123, 456, generation)));
    assert!(actions(hwnd).is_empty(), "the active slide still owns the final hide");
    assert!(release(hwnd));
    assert_eq!(home(hwnd), None);
    canvas_push(&TEST_WM);
    assert_eq!(home(hwnd), None);
    assert_eq!(actions(hwnd), [2]);
}

#[test]
fn canvas_new_member_cannot_inherit_an_unowned_home_or_old_named_focus() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    let hwnd = 211;
    seed_slide(hwnd, false);
    move_to(hwnd, "to canvas", true);
    while_busy(hwnd, || {
        toggle(&TEST_WM, "to canvas");
        canvas_push(&TEST_WM);
    });
    assert_eq!(home(hwnd), None);
    assert!(snapshot().contains(&("to canvas".into(), vec![], true)));
    assert_eq!(actions(hwnd), [2, 0, LAYOUT, 2]);
}

#[test]
fn named_idle_nonsilent_move_places_and_focuses_without_wm_lock() {
    let _test = NAMED_TEST.lock().unwrap_or_else(|err| err.into_inner());
    move_to(212, "open by move", false);
    let caller = current().id();
    assert_eq!(writes(212), [(0, caller), (LAYOUT, caller), (FOCUS, caller)]);
}
'''


if __name__ == "__main__":
    raise SystemExit(main())
