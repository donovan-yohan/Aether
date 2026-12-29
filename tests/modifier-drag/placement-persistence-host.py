#!/usr/bin/env python3
"""Run the real park journal and overlay placement policy with recording Win32 effects."""

import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "aetherwm/komorebi/src"


def item(source, start):
    """Select one whole declaration at its intended indentation."""
    indent = start[:len(start) - len(start.lstrip(" "))]
    matches = list(re.finditer("^" + re.escape(start), source, re.M))
    assert len(matches) == 1, start
    rest = source[matches[0].start():]
    end = re.search(r"^" + indent + r"\}$", rest, re.M)
    assert end, start
    return rest[:end.end()]


def run():
    # A predecessor checkout can use the same fixture and assertions.
    src = Path(os.environ.get("AETHER_FIXTURE_SOURCE", SRC)).resolve()
    animation = (src / "animation/workspace.rs").read_text()
    api = (src / "windows_api.rs").read_text()
    rotate = re.search(
        r"(?ms)^ {16}for thumbnail in &mut running\.thumbnails \{.*?^ {16}\}", animation
    )
    assert rotate and animation.count("for thumbnail in &mut running.thumbnails {") == 1
    harness = HARNESS.replace("LANE_PATH", json.dumps(str(src / "placement_lane.rs"), ensure_ascii=False))
    harness = harness.replace("PARK_PATH", json.dumps(str(src / "park.rs"), ensure_ascii=False))
    harness = harness.replace("RESERVE_PARK", item(api, "    pub(crate) fn reserve_park_placement("))
    harness = harness.replace("DEFER_REPAIR", item(api, "    pub(crate) fn defer_modifier_repair("))
    harness = harness.replace("ENQUEUE", item(api, "fn enqueue_placement("))
    harness = harness.replace("DRAG_KIND", item((src / "window_manager_event.rs").read_text(), "pub enum ModifierDragKind"))
    window = (src / "window.rs").read_text()
    marker_impl = ''
    if "pub(crate) fn begin_stale_hide_marker(" in window:
        marker_impl = '\n'.join(item(window, declaration) for declaration in (
            "    pub(crate) fn begin_stale_hide_marker(", "    pub(crate) fn finish_stale_hide_marker(",
        ))
    harness = harness.replace("STALE_MARKER_IMPL", marker_impl)
    harness = harness.replace("HAS_MARKER", "true" if marker_impl else "false")
    for marker, declaration in [("SAME_TARGETS", "    fn has_same_targets("), ("PLACE", "    fn place(&mut self)")]:
        harness = harness.replace(marker, item(animation, declaration))
    harness = harness.replace("TRANSFER_AUTHORITY", rotate[0])
    with tempfile.TemporaryDirectory(prefix="aether-placement-") as name:
        root = Path(name)
        (root / "Cargo.toml").write_text('''[package]
name = "placement-persistence-host"
version = "0.0.0"
edition = "2024"
[lib]
path = "fixture.rs"
[dependencies]
color-eyre = "0.6"
lazy_static = "1.5"
parking_lot = "0.12"
serde_json = "1.0"
tracing = "0.1"
''')
        (root / "fixture.rs").write_text(harness, encoding="utf-8")
        return subprocess.run(
            ["cargo", "test", "--manifest-path", str(root / "Cargo.toml"), "--", "--test-threads=1"],
            env={**os.environ, "AETHER_TEST_DATA": str(root)}, timeout=120,
        ).returncode


HARNESS = r'''
#![allow(dead_code)] // Full production modules; only these fixture entrypoints are used.
#[path = LANE_PATH]
mod placement_lane;
#[path = PARK_PATH]
mod park;

use color_eyre::eyre;
use std::{collections::HashMap, path::PathBuf, sync::LazyLock, time::Instant};
use std::sync::mpsc::{Receiver, Sender};
use parking_lot::Mutex;
use placement_lane::Animation as Ticket;


type Point = (i32, i32);
const PARK: Point = (-24000, -24000);
const WATCHDOG: std::time::Duration = std::time::Duration::from_secs(4);
static DATA_DIR: LazyLock<PathBuf> = LazyLock::new(|| std::env::var_os("AETHER_TEST_DATA").unwrap().into());
static NATIVE: LazyLock<Mutex<HashMap<isize, Point>>> = LazyLock::new(Mutex::default);
static OWNERS: LazyLock<Mutex<HashMap<isize, (u32, u32)>>> = LazyLock::new(Mutex::default);
static WRITES: Mutex<Vec<(isize, Point)>> = Mutex::new(Vec::new());
static FAIL: Mutex<Option<(isize, Point)>> = Mutex::new(None);
type Hold = (isize, Point, Sender<()>, Receiver<()>);
static HOLD: Mutex<Option<Hold>> = Mutex::new(None);

fn effect(hwnd: isize, point: Point) -> eyre::Result<()> {
    let hold = {
        let mut hold = HOLD.lock();
        (hold.as_ref().is_some_and(|(h, p, ..)| (*h, *p) == (hwnd, point)))
            .then(|| hold.take().unwrap())
    };
    if let Some((_, _, entered, release)) = hold {
        entered.send(()).unwrap();
        release.recv_timeout(WATCHDOG).unwrap();
    }
    if *FAIL.lock() == Some((hwnd, point)) {
        eyre::bail!("fixture native restore failed");
    }
    *NATIVE.lock().get_mut(&hwnd).unwrap() = point;
    WRITES.lock().push((hwnd, point));
    Ok(())
}

extern crate self as windows;
mod core {
    #[derive(Clone, Copy, PartialEq)]
    pub struct Rect(pub i32, pub i32);
    pub type Result<T> = color_eyre::eyre::Result<T>;
}
mod window_manager_event {
    #[derive(Copy, Clone)]
    DRAG_KIND
}
mod hypr { pub mod binds {
    pub struct ModifierDragCompletion(pub isize, pub crate::window_manager_event::ModifierDragKind);
} }
mod process_event { pub fn before_modifier_recovery(_: isize) {} }
macro_rules! as_ptr { ($hwnd:expr) => { $hwnd }; }
mod windows_api {
    pub enum ModifierRecovery {
        Park { x: i32, y: i32, origin: crate::park::ParkOrigin },
        Layout(crate::core::Rect),
    }
}
#[allow(non_snake_case, clippy::upper_case_acronyms)]
mod Win32 {
    pub mod Foundation {
        #[derive(Copy, Clone)]
        pub struct HWND(pub isize);
        #[derive(Default)]
        pub struct RECT { pub left: i32, pub top: i32 }
        pub struct Bool(pub bool);
        impl Bool { pub fn as_bool(self) -> bool { self.0 } }
    }
    pub mod UI { pub mod WindowsAndMessaging {
        use crate::{effect, NATIVE};
        use super::super::Foundation::*;
        pub const SWP_NOACTIVATE: u16 = 1;
        pub const SWP_NOSIZE: u16 = 2;
        pub const SWP_NOZORDER: u16 = 4;
        pub unsafe fn IsWindow(hwnd: Option<HWND>) -> Bool {
            Bool(hwnd.is_some_and(|h| NATIVE.lock().contains_key(&h.0)))
        }
        pub unsafe fn GetWindowRect(hwnd: HWND, rect: &mut RECT) -> crate::core::Result<()> {
            let native = NATIVE.lock();
            let &(left, top) = native.get(&hwnd.0).ok_or_else(|| color_eyre::eyre::eyre!("gone"))?;
            *rect = RECT { left, top };
            Ok(())
        }
        pub unsafe fn SetWindowPos(hwnd: HWND, _: Option<HWND>, x: i32, y: i32, _: i32, _: i32, _: u16) -> crate::core::Result<()> {
            effect(hwnd.0, (x, y))
        }
    } }
}

use std::sync::atomic::{AtomicBool, Ordering};
mod desktop_reveal {
    pub fn stale_repair_ticket(_: isize, _: (u32, u32)) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true))
    }
}
static REPAIR_CAN_RUN: AtomicBool = AtomicBool::new(true);
static HIDDEN_HWNDS: LazyLock<Mutex<Vec<isize>>> = LazyLock::new(Default::default);
struct DesktopHide { owner: (u32, u32) }
static DESKTOP_HIDDEN: LazyLock<Mutex<HashMap<isize, DesktopHide>>> = LazyLock::new(Default::default);
static STALE_HIDE_WRITES: LazyLock<std::sync::Mutex<std::collections::HashSet<isize>>> = LazyLock::new(Default::default);
struct Window;
impl Window {
STALE_MARKER_IMPL
}
use windows_api::ModifierRecovery;
use Win32::{Foundation::{HWND, RECT}, UI::WindowsAndMessaging::GetWindowRect};
struct WindowPlacementAnimation { ticket: Ticket }
ENQUEUE
struct WindowsApi;
fn native_placement(hwnd: isize, owner: (u32, u32), write: impl FnOnce() -> eyre::Result<()> + Send + 'static)
    -> impl FnOnce() -> eyre::Result<()> + Send + 'static {
    move || {
        if owner.0 == 0 || WindowsApi::window_thread_process_id(hwnd) != owner {
            eyre::bail!("fixture invalid native owner");
        }
        write()
    }
}
impl WindowsApi {
    #[allow(dead_code)]
    fn stale_repair_should_run(_: isize, _: (u32, u32), _: &std::sync::atomic::AtomicBool) -> bool {
        REPAIR_CAN_RUN.load(Ordering::Acquire)
    }
    fn window_thread_process_id(hwnd: isize) -> (u32, u32) {
        if !NATIVE.lock().contains_key(&hwnd) { return (0, 0); }
        OWNERS.lock().get(&hwnd).copied().unwrap_or((1, 1))
    }
    fn move_outer_origin_now(hwnd: isize, x: i32, y: i32, _: bool) -> eyre::Result<()> {
        effect(hwnd, (x, y))
    }
    fn position_window_now(hwnd: isize, rect: &core::Rect, _: bool) -> eyre::Result<()> {
        effect(hwnd, (rect.0, rect.1))
    }
DEFER_REPAIR
    fn place_animation(hwnd: isize, layout: &core::Rect, _: bool, ticket: &Ticket, _: bool) -> eyre::Result<()> {
        let layout = *layout;
        placement_lane::dispatch(hwnd, true, Some(ticket), move || effect(hwnd, (layout.0, layout.1)), |_| {})
            .unwrap_or(Ok(()))
    }
RESERVE_PARK
}

struct Move {
    hwnd: isize,
    frame: core::Rect,
    start_rect: core::Rect,
    target: Option<core::Rect>,
    strip: bool,
    layout: Option<(core::Rect, bool)>,
    placement: Option<Ticket>,
}
struct WindowsCommand { work_area: core::Rect, windows: Vec<Move> }
struct Animation { work_area: core::Rect, windows: bool, placed: Option<Instant>, thumbnails: Vec<Move> }
impl Animation {
SAME_TARGETS
PLACE
    fn accept_same_targets(&mut self, command: &WindowsCommand) -> bool {
        let running = self;
        if !running.has_same_targets(command) { return false; }
TRANSFER_AUTHORITY
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn file() -> PathBuf { DATA_DIR.join("aether-parked.json") }
    fn journal(hwnd: isize) -> Option<Point> {
        serde_json::from_str::<Vec<(isize, i32, i32)>>(&std::fs::read_to_string(file()).unwrap_or_else(|_| "[]".into()))
            .unwrap().into_iter().find_map(|(h, x, y)| (h == hwnd).then_some((x, y)))
    }
    fn hold(hwnd: isize, point: Point) -> (Receiver<()>, Sender<()>) {
        let (entered, observe) = channel();
        let (release, blocked) = channel();
        assert!(HOLD.lock().replace((hwnd, point, entered, blocked)).is_none());
        (observe, release)
    }
    fn settled(hwnd: isize) { placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap(); }

    use hypr::binds::ModifierDragCompletion;
    use window_manager_event::ModifierDragKind::{Move as DragMove, Resize};

    fn preview_after_park(hwnd: isize, owner: (u32, u32)) {
        NATIVE.lock().insert(hwnd, (210, 310));
        park::park(hwnd);
        assert_eq!(NATIVE.lock()[&hwnd], PARK);
        OWNERS.lock().insert(hwnd, owner);
        NATIVE.lock().insert(hwnd, (420, 520));
    }

    #[test]
    fn replacement_move_keeps_its_completion_and_visible_position() {
        let hwnd = 251;
        let owner = (2, 1);
        preview_after_park(hwnd, owner);
        let mut completion = Some(ModifierDragCompletion(hwnd, DragMove { owner }));
        let repaired = park::repark_if_parked(hwnd, &mut completion).unwrap();
        settled(hwnd);
        assert_eq!(NATIVE.lock()[&hwnd], (420, 520));
        assert!(!repaired && completion.is_some());
    }

    #[test]
    fn replacement_resize_rolls_back_to_layout_instead_of_old_park() {
        let hwnd = 252;
        let owner = (1, 2);
        preview_after_park(hwnd, owner);
        let completion = ModifierDragCompletion(hwnd, Resize { owner, delta: (8, 0), edges: (1, 0) });
        park::recover_visible_preview(hwnd, core::Rect(620, 720), completion).unwrap();
        settled(hwnd);
        assert_eq!(NATIVE.lock()[&hwnd], (620, 720));
    }

    #[test]
    fn matching_drag_reasserts_the_park_and_preserves_its_origin() {
        let owner = (1, 1);
        for hwnd in [253, 254] {
            preview_after_park(hwnd, owner);
            if hwnd == 253 {
                let mut completion = Some(ModifierDragCompletion(hwnd, DragMove { owner }));
                assert!(park::repark_if_parked(hwnd, &mut completion).unwrap());
                assert!(completion.is_none());
            } else {
                let completion = ModifierDragCompletion(hwnd, Resize { owner, delta: (8, 0), edges: (1, 0) });
                park::recover_visible_preview(hwnd, core::Rect(620, 720), completion).unwrap();
            }
            settled(hwnd);
            assert_eq!(NATIVE.lock()[&hwnd], PARK);
            park::unpark(hwnd);
            assert_eq!(NATIVE.lock()[&hwnd], (210, 310));
        }
    }

    #[test]
    fn same_target_command_discards_only_the_departing_windows_tile_authority() {
        let (departing, staying) = (101, 102);
        NATIVE.lock().extend([(departing, (20, 30)), (staying, (60, 70))]);
        let target = (core::Rect(200, 300), false);
        let work_area = core::Rect(1000, 800);
        let tile = |hwnd| Move {
            hwnd, frame: core::Rect(20, 30), start_rect: core::Rect(0, 0), target: Some(target.0),
            strip: false, layout: Some(target), placement: Some(placement_lane::animate(hwnd)),
        };
        let mut running = Animation { work_area, windows: true, placed: None, thumbnails: vec![tile(departing), tile(staying)] };
        let command = WindowsCommand { work_area, windows: vec![
            Move { hwnd: departing, frame: core::Rect(20, 30), start_rect: core::Rect(0, 0), target: None,
                   strip: false, layout: None, placement: None },
            tile(staying),
        ] };
        assert!(running.accept_same_targets(&command));
        assert!(running.thumbnails[0].target.is_none());
        assert!(running.thumbnails[0].start_rect == command.windows[0].frame);
        assert!(running.thumbnails[1].target == Some(target.0));
        running.place();
        assert_eq!(NATIVE.lock().get(&staying), Some(&(200, 300)), "same target still places using fresh authority");
        assert_eq!(NATIVE.lock().get(&departing), Some(&(20, 30)), "removed layout must not place the old tile");
    }

    #[test]
    fn stale_park_applies_marker_only_after_native_offscreen_readback() {
        let hwnd = 241;
        let origin = (240, 340);
        NATIVE.lock().insert(hwnd, origin);
        REPAIR_CAN_RUN.store(false, Ordering::Release);
        park::reserve_park_owned(hwnd, Some((1, 1)), false)();
        settled(hwnd);
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&origin));
        assert!(!HIDDEN_HWNDS.lock().contains(&hwnd));
        assert!(!park::is_parked(hwnd));
        REPAIR_CAN_RUN.store(true, Ordering::Release);
        park::reserve_park_owned(hwnd, Some((1, 1)), false)();
        settled(hwnd);
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&PARK));
        assert!(HIDDEN_HWNDS.lock().contains(&hwnd), "applied park did not publish its marker");
        assert!(HAS_MARKER);
    }

    #[test]
    fn stale_presentation_park_cannot_replace_current_owners_ledger_row() {
        let hwnd = 240;
        let origin = (240, 340);
        NATIVE.lock().insert(hwnd, origin);
        park::park(hwnd);
        let before = WRITES.lock().len();
        park::reserve_park_owned(hwnd, Some((2, 2)), false)();
        settled(hwnd);
        assert_eq!(WRITES.lock().len(), before);
        assert_eq!(journal(hwnd), Some(origin));
        park::unpark(hwnd);
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&origin));
        assert_eq!(journal(hwnd), None);
    }

    #[test]
    fn failed_native_unpark_remains_durable_and_can_be_retried() {
        let hwnd = 201;
        let origin = (201, 301);
        NATIVE.lock().insert(hwnd, origin);
        park::park(hwnd);
        assert_eq!(journal(hwnd), Some(origin));
        *FAIL.lock() = Some((hwnd, origin));
        park::unpark(hwnd);
        *FAIL.lock() = None;
        assert!(!park::is_parked(hwnd) && park::original(hwnd).is_none());
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&PARK));
        assert_eq!(journal(hwnd), Some(origin));
        park::unpark(hwnd);
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&origin));
        assert_eq!(journal(hwnd), None);
    }

    #[test]
    fn old_completion_preserves_new_park_and_unpark_order() {
        let hwnd = 203;
        let origin = (203, 303);
        let new_origin = (204, 304);
        NATIVE.lock().insert(hwnd, origin);
        park::park(hwnd);
        let (entered, release) = hold(hwnd, origin);
        park::unpark_with_mode(hwnd, false);
        entered.recv_timeout(WATCHDOG).unwrap();
        let pending = (park::is_parked(hwnd), park::original(hwnd), journal(hwnd));
        // A deliberate new native layout between the queued opposite intents.
        placement_lane::reserve(hwnd, false, move || effect(hwnd, new_origin).unwrap())();
        park::park(hwnd);
        let new_intent = (park::is_parked(hwnd), journal(hwnd));
        release.send(()).unwrap();
        settled(hwnd);
        assert_eq!(pending, (false, None, Some(origin)));
        assert_eq!(new_intent, (true, Some(origin)));
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&PARK));
        assert_eq!(park::original(hwnd), Some(new_origin));
        assert_eq!(journal(hwnd), Some(new_origin));
        park::unpark(hwnd);
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&new_origin));
        assert_eq!(journal(hwnd), None);
    }

    #[test]
    fn failure_then_new_park_inherits_offscreen_recovery() {
        let hwnd = 205;
        let origin = (205, 305);
        NATIVE.lock().insert(hwnd, origin);
        park::park(hwnd);
        *FAIL.lock() = Some((hwnd, origin));
        park::unpark(hwnd);
        *FAIL.lock() = None;
        park::park(hwnd);
        assert_eq!(park::original(hwnd), Some(origin));
        assert_eq!(journal(hwnd), Some(origin));
        park::unpark(hwnd);
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&origin));
        assert_eq!(journal(hwnd), None);
    }

    #[test]
    fn exit_child() {
        if std::env::var_os("AETHER_TEST_EXIT_CHILD").is_none() { return; }
        let hwnd = 210;
        let origin = (210, 310);
        NATIVE.lock().extend([(hwnd, origin), (212, (212, 312))]);
        park::park(hwnd);
        park::park(212);
        assert_eq!(journal(hwnd), Some(origin));
        let never_run = placement_lane::reserve(hwnd, false, || panic!("never release the prior write"));
        park::unpark_with_mode(hwnd, false);
        assert!(!park::is_parked(hwnd));
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&PARK));
        std::hint::black_box(&never_run);
        std::process::exit(86);
    }

    #[test]
    fn startup_recovers_queued_unpark_after_exit_and_retains_failed_retries() {
        // The child terminates with the real unpark queued but not started.
        let status = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "tests::exit_child"])
            .env("AETHER_TEST_EXIT_CHILD", "1").status().unwrap();
        assert_eq!(status.code(), Some(86));
        let (hwnd, peer) = (210, 211);
        let origin = (210, 310);
        assert_eq!(journal(hwnd), Some(origin), "the next process must have the queued restore point");
        NATIVE.lock().extend([(hwnd, PARK), (peer, (66, 77)), (212, PARK)]);
        *FAIL.lock() = Some((hwnd, origin));
        park::restore_left_over();
        *FAIL.lock() = None;
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&PARK));
        assert_eq!(journal(hwnd), Some(origin));
        assert_eq!(NATIVE.lock().get(&212), Some(&(212, 312)));
        assert_eq!(journal(212), None);
        park::park(peer);
        assert_eq!(journal(hwnd), Some(origin), "peer persistence must preserve startup failures");
        assert_eq!(journal(peer), Some((66, 77)));
        park::unpark(hwnd);
        assert_eq!(NATIVE.lock().get(&hwnd), Some(&origin));
        assert_eq!(journal(hwnd), None);
    }
}
'''

if __name__ == "__main__":
    raise SystemExit(run())