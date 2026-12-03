#!/usr/bin/env python3
"""Run the real first-membership/layout branch with recording Win32 boundaries."""
import os
from pathlib import Path
import subprocess
import tempfile

root = Path(os.environ.get('AETHER_PROBE_SOURCE', Path(__file__).resolve().parents[2]))
source = Path(os.environ.get('AETHER_FIRST_ADMISSION_SOURCE', root / 'aetherwm/komorebi/src/process_event.rs')).read_text()
start = source.index('                            let legacy_float = ')
end = source.index('\n                        }\n\n                        if workspace_contains_window {', start)
body = source[start:end]
assert body.count('open_floating::claim(') == 1
repair = 'break \'admit_first;' in body
native = (root / 'aetherwm/komorebi/src/workspace.rs').read_text()
geometry = ''
foreground = ''
api = (root / 'aetherwm/komorebi/src/windows_api.rs').read_text()
api_start = '    pub(crate) fn launcher_first_tile('
chooser_source = (root / 'aetherwm/komorebi/src/hypr/open_floating.rs').read_text()
def section(text, start, end):
    i = text.index(start)
    return text[i:text.index(end, i)]
chooser_state = section(chooser_source, 'struct Root {', 'impl Reservation {')
chooser_state = section(chooser_state, 'struct Root {', 'impl Root {') + chooser_state[chooser_state.index('struct Reservation {'):]
chooser_live = section(chooser_source, '    fn live(&self)', '    fn root(&self')
chooser_logic = section(chooser_source, 'fn observation_matches(', '#[cfg(test)]\nmod tests')
chooser_logic = chooser_logic.replace(section(chooser_logic, 'fn physical_monitor(', 'pub(crate) fn defer('), '')
chooser_logic = chooser_logic.replace('SLOT.lock()', 'SLOT.lock().unwrap()').replace('pub(crate) fn claim(', 'fn claim_inner(')
defer_call = section(source, '        if matches!(event, WindowManagerEvent::Show(_, _) | WindowManagerEvent::Manage(_) | WindowManagerEvent::Uncloak(_, _))', '        #[allow(clippy::useless_asref)]')
ignore_uncloak = section(source, '                if matches!(event, WindowManagerEvent::Uncloak(_, _))', '                } else {') + '                }'
bind_start = '            match std::mem::replace(&mut reservation.phase'
bind_and_replay = section(chooser_source, bind_start, '    let mut floated = false;').rsplit('    }', 1)[0]
read_receipt = section(chooser_source, '            match &reservation.phase {\n                Phase::Bound(child)', '        }\n        std::thread::sleep')
max_pending = section(chooser_source, 'const MAX_PENDING:', 'static SLOT:')
inline = section(api, '    pub(crate) fn launcher_position(', '    fn position_window_now(')
api_body = inline + section(api, '    fn position_window_owned_now(', '    pub fn bring_window_to_top(')
center = section((root / 'aetherwm/komorebi/src/window.rs').read_text(), '    pub fn center(', '    pub fn set_position(')
ordinary_submit = section(api, 'fn submit_placement(', 'impl WindowsApi {')
plan = native[native.index("struct LauncherTile<'a>"):native.index('#[allow(clippy::struct_field_names)]')] if api_body else ''
insertion = (section(native, '    pub fn new_container_for_window(', "    /// Set a window rule's state")
             + section(native, '    pub fn container_idx_from_current_point(', '    pub fn hwnd_from_exe(')
             + section(native, '    pub fn insert_container_at_idx(', '    pub fn container_idx_for_window('))
tree = (root / 'aetherwm/komorebi/src/dwindle_tree.rs').read_text()
tree = '\n'.join(line for line in section(tree, 'use crate::core::Rect;', '#[cfg(test)]\n#[test]').splitlines()
                 if line != 'use parking_lot::Mutex;').replace('TREES.lock()', 'TREES.lock().unwrap()')
tree += '\nfn contains(node:' + (root / 'aetherwm/komorebi/src/dwindle_tree.rs').read_text().split('fn contains(node:', 1)[1]
lanes = root / 'aetherwm/komorebi/src/placement_lane.rs'
if repair:
    body = "'admit_first: {\n" + body + '\n}'
    geometry = native[native.index('    pub(crate) fn admit_launcher_tile('):native.index('    pub(crate) fn update_launcher_tiles(')]
    foreground = source[source.index('    fn reconcile_first_launcher_foreground('):source.index('    fn launcher_observation(')]

fixture = r'''
extern crate self as tracing;
extern crate self as eyre;
extern crate self as workspace;
extern crate self as core;
extern crate self as komorebi_layouts;
mod animation { pub static FORCE_SPLIT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0); }
#[derive(Clone, Copy, Default)]
struct DwindleLayoutOptions { flips: u32, ratios: [f32; 4], split_width_multiplier: Option<f32>, default_ratio: Option<f32> }
#[derive(Clone, Copy)]
enum DefaultLayout { BSP }
#[derive(Clone, Copy, Default)]
enum Layout { #[default] Other, Default(DefaultLayout) }
#[derive(Clone, Copy)]
struct LayoutOptions { dwindle: Option<DwindleLayoutOptions> }
extern crate self as windows_api;
type LauncherPeerPlacement = (isize, (u32,u32), Rect);
use std::collections::HashMap;
#[macro_export]
macro_rules! info { ($($anything:tt)*) => {{}} }
#[macro_export]
macro_rules! debug { ($($anything:tt)*) => {{}} }
#[macro_export]
macro_rules! warn { ($($anything:tt)*) => {{}} }
#[macro_export]
macro_rules! bail { ($e:literal) => { return Err($e) } }
#[macro_export]
macro_rules! eyre { ($e:literal) => { $e } }
/* LANE */
/* PLAN */
use std::{cell::{Cell, RefCell}, collections::VecDeque, sync::atomic::{AtomicBool, Ordering}};
type Result<T> = std::result::Result<T, &'static str>;
type Owner = (u32, u32);
static INITIAL_CONFIGURATION_LOADED: AtomicBool = AtomicBool::new(true);
static CENTER_WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
fn rect(left: isize) -> Rect { Rect {left: left as i32, ..Rect::default()} }
impl Rect {
    fn contains_point(self, (x,y): (i32,i32)) -> bool { self.left <= x && x < self.left + self.right && self.top <= y && y < self.top + self.bottom }
    fn add_padding(&mut self, padding: i32) { self.left += padding; self.top += padding; self.right -= 2*padding; self.bottom -= 2*padding; }
}
struct Point { x:i32, y:i32 }
#[derive(Clone, Copy)]
struct HWND(isize);
const HWND_TOP: HWND = HWND(0);
macro_rules! as_ptr { ($h:expr) => { $h }; }
#[derive(Clone, Copy)]
struct SetWindowPosition(u32);
impl SetWindowPosition {
    const NO_ACTIVATE: Self = Self(1);
    const NO_SEND_CHANGING: Self = Self(2);
    const NO_COPY_BITS: Self = Self(4);
    const FRAME_CHANGED: Self = Self(8);
    const NO_Z_ORDER: Self = Self(16);
    fn bits(self) -> u32 { self.0 }
}
impl std::ops::BitOr for SetWindowPosition {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self { Self(self.0 | rhs.0) }
}
impl std::ops::BitOrAssign for SetWindowPosition {
    fn bitor_assign(&mut self, rhs: Self) { self.0 |= rhs.0; }
}
static FLOATING_WINDOW_TOGGLE_ASPECT_RATIO: FixtureAspectLock = FixtureAspectLock;
struct FixtureAspectLock;
impl FixtureAspectLock { fn lock(&self) -> &Self { self } fn width_and_height(&self) -> (i32,i32) { (4,3) } }
struct WindowPlacementAnimation { owner: Owner, ticket: placement_lane::Animation }
/* ORDINARY_SUBMIT */
// Only the native thread context is omitted at ordinary lane entry.
fn native_placement(hwnd: isize, owner: Owner, write: impl FnOnce() -> Result<()> + Send + 'static) -> impl FnOnce() -> Result<()> + Send + 'static {
    move || {
        if WindowsApi::window_thread_process_id(hwnd) != owner { return Err("owner changed before ordinary dispatch"); }
        write()
    }
}
thread_local! {
    static PHYSICAL: Cell<isize> = const { Cell::new(1) };
    static NATIVE_FOREGROUND: Cell<Option<isize>> = const { Cell::new(None) };
    static NATIVE_OWNER: Cell<Owner> = const { Cell::new((41,25)) };
    static FRESH_ACTIVATION: Cell<bool> = const { Cell::new(true) };
    static REFUSE: Cell<bool> = const { Cell::new(false) };
    static BOUNCE: Cell<bool> = const { Cell::new(false) };
    static BOUNCE_BEFORE_READBACK: Cell<bool> = const { Cell::new(false) };
    static PEER_OWNER: Cell<Owner> = const { Cell::new((51,61)) };
    static PEER_SWAP: Cell<u8> = const { Cell::new(0) };
    static RULE_MOVE: Cell<Option<isize>> = const { Cell::new(None) };
    static RULE_REPLACE: Cell<bool> = const { Cell::new(false) };
    static PEER_RECT: Cell<i32> = const { Cell::new(100) };
    static PEER_VISIBLE: Cell<bool> = const { Cell::new(true) };
    static BOUNCE_ON_HIDE: Cell<bool> = const { Cell::new(false) };
    static TARGET_GLOBALS: Cell<usize> = const { Cell::new(0) };
    static REPLACE: Cell<bool> = const { Cell::new(false) };
    static TAKE_FOREGROUND: Cell<bool> = const { Cell::new(false) };
    static SWEEP_MOVE: Cell<bool> = const { Cell::new(false) };
    static DO_FALLBACK_PROBE: Cell<bool> = const { Cell::new(false) };
    static AT_FALLBACK: Cell<bool> = const { Cell::new(false) };
    static MEASURE_READS: Cell<usize> = const { Cell::new(0) };
    static FALLBACK_FAULT: Cell<u8> = const { Cell::new(0) };
    static A_PEER_RECT: Cell<i32> = const { Cell::new(100) };
    static FIRST_PEER_RECT: Cell<i32> = const { Cell::new(120) };
    static MOVE_IN_SHADOW_OF: Cell<Option<isize>> = const { Cell::new(None) };
    static FAIL_A_PEER_WRITE: Cell<bool> = const { Cell::new(false) };
    static QUIT_IN_A_PEER_SHADOW: Cell<bool> = const { Cell::new(false) };
    static QUIT: Cell<bool> = const { Cell::new(false) };
    static CENTER_FAULT: Cell<CenterFault> = const { Cell::new(CenterFault::None) };
    static CENTER_RECT: Cell<Option<Rect>> = const { Cell::new(None) };
}
struct WindowsApi;
impl WindowsApi {
    /* API_BODY */
    fn window_thread_process_id(hwnd: isize) -> Owner {
        if hwnd == PEER.hwnd {
            if PEER_RECT.get() == 50 && SWEEP_MOVE.take() {
                PHYSICAL.set(1);
                AT_FALLBACK.set(DO_FALLBACK_PROBE.get());
                effect("final-peer-sweep");
            }
            PEER_OWNER.get()
        } else if hwnd == A_PEER.hwnd { (71,81) }
        else if hwnd == FIRST_PEER.hwnd { (72,82) }
        else { NATIVE_OWNER.get() }
    }
    fn window_rect(hwnd: isize) -> Result<Rect> {
        if hwnd == PEER.hwnd { return Ok(rect(PEER_RECT.get() as isize)); }
        if hwnd == A_PEER.hwnd { return Ok(rect(A_PEER_RECT.get() as isize)); }
        if hwnd == FIRST_PEER.hwnd { return Ok(rect(FIRST_PEER_RECT.get() as isize)); }
        assert_eq!(hwnd, APP.hwnd);
        match CENTER_FAULT.get() {
            CenterFault::OwnerDuringMeasure => { CENTER_FAULT.set(CenterFault::None); NATIVE_OWNER.set((42,26)); }
            CenterFault::MoveDuringMeasure => { CENTER_FAULT.set(CenterFault::None); PHYSICAL.set(1); }
            _ => (),
        }
        Ok(Rect {right: 64, bottom: 48, ..Rect::default()})
    }
    fn cursor_pos() -> Result<Point> {
        if AT_FALLBACK.get() {
            MEASURE_READS.set(MEASURE_READS.get()+1);
            if MEASURE_READS.get() == 2 {
                effect("fallback-cursor");
                match FALLBACK_FAULT.get() {
                    1 => PHYSICAL.set(2),
                    2 => NATIVE_OWNER.set((42,26)),
                    _ => (),
                }
            }
            Ok(Point {x:10,y:35}) // left edge of A's 100×80 tile, not default append-after
        } else { Ok(Point {x:90,y:35}) }
    }
    fn shadow_rect(hwnd: HWND) -> Result<Rect> {
        if hwnd.0 == A_PEER.hwnd && QUIT_IN_A_PEER_SHADOW.take() {
            effect("quit-in-peer-shadow");
            QUIT.set(true);
        }
        if MOVE_IN_SHADOW_OF.get() == Some(hwnd.0) {
            MOVE_IN_SHADOW_OF.set(None);
            effect("move-in-peer-shadow");
            PHYSICAL.set(if hwnd.0 == A_PEER.hwnd { 2 } else { 1 });
        }
        if hwnd.0 == APP.hwnd && AT_FALLBACK.get() && FALLBACK_FAULT.get() == 3 {
            PHYSICAL.set(2);
            effect("fallback-native-observation");
        }
        Ok(Rect::default())
    }
    fn set_window_pos(hwnd: HWND, rect: &Rect, _: HWND, flags: u32) -> Result<()> {
        assert_ne!(flags & SetWindowPosition::NO_ACTIVATE.bits(), 0);
        if flags & SetWindowPosition::NO_Z_ORDER.bits() == 0 {
            assert_eq!(hwnd.0, APP.hwnd);
            if CENTER_FAULT.get() == CenterFault::NativeRefusal {
                effect("center-refused"); return Err("native center refused");
            }
            if NATIVE_OWNER.get() != (41,25) { effect("replacement-center"); }
            CENTER_WRITES.fetch_add(1, Ordering::SeqCst);
            effect("center");
            CENTER_RECT.set(Some(*rect));
            if CENTER_FAULT.get() == CenterFault::MoveAfterWrite { PHYSICAL.set(1); }
            return Ok(());
        }
        if hwnd.0 == APP.hwnd {
            effect(if AT_FALLBACK.get() || rect.left == 1 { "a-child-write" } else { "launcher-write" });
            if REPLACE.get() { NATIVE_OWNER.set((42,26)); return Err("replacement"); }
            if REFUSE.get() && rect.left == 2 { return Err("injected write refusal"); }
            if !AT_FALLBACK.get() {
                PHYSICAL.set(if BOUNCE_BEFORE_READBACK.get() { 1 } else { rect.left as isize });
            }
            if PEER_SWAP.get() == 2 { PEER_OWNER.set((52,62)); PEER_RECT.set(144); }
            if TAKE_FOREGROUND.get() { NATIVE_FOREGROUND.set(Some(PEER.hwnd)); }
            return Ok(());
        }
        if hwnd.0 == A_PEER.hwnd {
            effect(if rect.left == 100 { "a-peer-inverse" } else { "a-peer-write" });
            A_PEER_RECT.set(rect.left);
            if rect.left != 100 && FAIL_A_PEER_WRITE.take() {
                // A failed native call is not an assurance that no effect occurred.
                effect("a-peer-ambiguous-error");
                return Err("native peer write failed after changing bounds");
            }
            return Ok(());
        }
        if hwnd.0 == FIRST_PEER.hwnd {
            effect(if rect.left == 120 { "first-peer-inverse" } else { "first-peer-write" });
            FIRST_PEER_RECT.set(rect.left);
            return Ok(());
        }
        assert_eq!(hwnd.0, PEER.hwnd);
        if PEER_OWNER.get() == (52,62) { effect("replacement-write"); }
        PEER_RECT.set(rect.left);
        if rect.left == 100 {
            effect("peer-rollback");
        } else {
            effect("peer-layout");
            if BOUNCE.get() { PHYSICAL.set(1); }
            if PEER_SWAP.get() == 3 { PEER_OWNER.set((52,62)); PEER_RECT.set(144); }
        }
        Ok(())
    }
    fn foreground_window() -> Result<isize> { NATIVE_FOREGROUND.get().ok_or("no foreground") }
}
mod desktop_reveal {
    pub fn native_foreground_fresh(id: u64, hwnd: isize, owner: super::Owner) -> bool {
        super::FRESH_ACTIVATION.get() && id == 7 && hwnd == super::APP.hwnd && owner == (41,25)
    }
}
mod dwindle_tree { use std::sync::Mutex; /* DWINDLE */ }
fn unique_monitor_index(indices: impl Iterator<Item = isize>, actual: isize) -> Option<usize> {
    indices.enumerate().find_map(|(idx,id)| (id == actual).then_some(idx))
}
thread_local! { static EFFECTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) }; }
fn effect(s: &'static str) { EFFECTS.with(|e| e.borrow_mut().push(s)); }
fn effects() -> Vec<&'static str> { EFFECTS.with(|e| std::mem::take(&mut *e.borrow_mut())) }
#[derive(Clone, Copy, PartialEq, Debug)]
struct Window { hwnd: isize, legacy_float: bool }
impl Window {
    /* CENTER */
    fn set_position(&self, layout: &Rect, top: bool) -> Result<()> {
        let hwnd = self.hwnd;
        let layout = *layout;
        submit_placement(hwnd, true, None, move || WindowsApi::position_window_owned_now(hwnd, &layout, top, None))
    }
    fn focus(self, _: bool) -> Result<()> { effect("focus"); Ok(()) }
    fn hide(self) {
        effect("hide-peer");
        if self == PEER {
            PEER_VISIBLE.set(false);
            if BOUNCE_ON_HIDE.get() { PHYSICAL.set(1); }
        }
    }
}
#[derive(Clone, Copy)]
enum WindowManagerEvent { Show(WinEvent, Window), Uncloak(WinEvent, Window), Manage(Window), TopLevelObservation(WinEvent, Window, Owner, u64) }
impl WindowManagerEvent {
    fn hwnd(self) -> isize { self.window().hwnd }
    fn window(self) -> Window { match self { Self::Show(_,w) | Self::Uncloak(_,w) | Self::Manage(w) | Self::TopLevelObservation(_,w,..) => w } }
}
#[derive(Clone, Copy)]
enum WinEvent { ObjectShow, ObjectUncloaked, SystemForeground }
fn show(w: Window) -> WindowManagerEvent { WindowManagerEvent::Show(WinEvent::ObjectShow, w) }
#[derive(Clone, Copy)]
enum Placement { None, Center, CenterAndResize }
impl Placement {
    fn should_center(self) -> bool { !matches!(self, Self::None) }
    fn should_resize(self) -> bool { matches!(self, Self::CenterAndResize) }
}
#[derive(Clone, Copy)]
enum WindowContainerBehaviour { Create, Append }
struct Behaviour {
    float_override: bool, floating_layer_override: bool, current_behaviour: WindowContainerBehaviour,
    float_override_placement: Placement, floating_layer_placement: Placement, float_rule_placement: Placement,
}
#[derive(Clone, Copy, Default)]
enum WorkspaceLayer { Floating, #[default] Tiling }
#[derive(Clone, Default)]
struct Container { windows: VecDeque<Window>, id: String }
trait FixtureRing {
    fn insert_respecting_locks(&mut self, idx: usize, container: Container) -> usize;
    fn remove_respecting_locks(&mut self, idx: usize) -> Option<Container>;
}
impl FixtureRing for Vec<Container> {
    fn insert_respecting_locks(&mut self, idx: usize, container: Container) -> usize {
        let idx = idx.min(self.len()); self.insert(idx,container); idx
    }
    fn remove_respecting_locks(&mut self, idx: usize) -> Option<Container> { (idx < self.len()).then(|| self.remove(idx)) }
}
static IDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
impl Container {
    fn windows(&self) -> &VecDeque<Window> { &self.windows }
    fn windows_mut(&mut self) -> &mut VecDeque<Window> { &mut self.windows }
    fn add_window(&mut self, w: Window) { if self.id.is_empty() { self.id = IDS.fetch_add(1, Ordering::SeqCst).to_string(); } self.windows.push_back(w); }
    fn focus_window(&mut self, _: usize) {}
}
#[derive(Clone, Default)]
struct Globals { work_area: Rect }
#[derive(Clone, Default)]
struct Workspace {
    tile: bool, globals: Globals, layer: WorkspaceLayer, floats: VecDeque<Window>, containers: Vec<Container>, failed: bool,
    resize_dimensions: Vec<Option<Rect>>, latest_layout: Vec<Rect>, layout: Layout, layout_base: (), layout_options: Option<LayoutOptions>,
    focus: usize, preselected_container_idx: Option<usize>,
    window_container_behaviour: (), display: isize,
}
trait OptionExt<T> { fn ok_or_eyre(self, msg: &'static str) -> Result<T>; }
impl<T> OptionExt<T> for Option<T> {
    fn ok_or_eyre(self, msg: &'static str) -> Result<T> { self.ok_or(msg) }
}
impl Workspace {
    fn contains_window(&self, hwnd: isize) -> bool { self.floats.iter().any(|w| w.hwnd == hwnd) || self.container_idx_for_window(hwnd).is_some() }
    fn floating_windows_mut(&mut self) -> &mut VecDeque<Window> { &mut self.floats }
    fn floating_windows(&self) -> &VecDeque<Window> { &self.floats }
    fn containers(&self) -> &[Container] { &self.containers }
    fn focused_container_mut(&mut self) -> Option<&mut Container> { self.containers.last_mut() }
    /* INSERTION */
    fn focused_container_idx(&self) -> usize { self.focus }
    fn focus_container(&mut self, index: usize) { self.focus = index; }
    fn containers_mut(&mut self) -> &mut Vec<Container> { &mut self.containers }
    fn container_idx_for_window(&self, hwnd: isize) -> Option<usize> { self.containers.iter().position(|c| c.windows.iter().any(|w| w.hwnd == hwnd)) }
    fn container_for_window(&self, hwnd: isize) -> Option<&Container> { self.container_idx_for_window(hwnd).map(|i| &self.containers[i]) }
    fn project_tiles(&self) -> Vec<Option<Rect>> { self.containers.iter().map(|_| Some(rect(self.display))).collect() }
    /* GEOMETRY */
    #[cfg(scoped_peer_turn)]
    fn update_inner(&mut self, animate: bool, _: Option<()>, _: bool, plan: Option<LauncherTile<'_>>) -> Result<bool> {
        assert!(!animate);
        let plan = plan.unwrap();
        let first = plan.first_plan.expect("launcher plan only; cannot issue native effects");
        #[cfg(guarded_split)]
        let slots = {
            if AT_FALLBACK.get() {
                let ids = self.containers.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
                let area = Rect { left:0, top:0, right:100, bottom:80 };
                self.latest_layout = first.split.expect("fallback must use the staged dwindle")
                    .project(&ids, &area, 0, dwindle_tree::Params { multiplier:1.0, default_ratio:0.5 }).unwrap();
            }
            &first.moves
        };
        #[cfg(not(guarded_split))]
        let slots = first;
        slots.set(self.containers.iter().enumerate().flat_map(|(idx,c)| c.windows.iter().map(move |w| (idx,w))).map(|(idx,&w)| {
            let tile = if AT_FALLBACK.get() { self.latest_layout[idx] } else { rect(if w == APP { self.display } else { 50 }) };
            (w, tile, false)
        }).collect());
        if PEER_SWAP.get() == 1 { PEER_OWNER.set((52,62)); }
        Ok(true)
    }
    fn update_launcher_tiles(&mut self, hwnd: isize, owner: Owner, consent: &dyn Fn() -> bool, rect: Option<Rect>) -> Result<()> {
        assert_eq!(owner, (41, 25));
        assert!(self.containers.iter().any(|c| c.windows.iter().any(|w| w.hwnd == hwnd)));
        assert!(consent());
        if let Some(rect) = rect {
            assert_eq!(rect.left as isize, self.display);
            effect("peer-layout");
            if self.containers.len() > 1 { PEER_RECT.set(50); }
            if BOUNCE.get() { PHYSICAL.set(1); }
        } else {
            effect("launcher-write");
        }
        if self.failed { Err("injected write refusal") } else { Ok(()) }
    }
}
struct Reveal(bool);
impl Reveal { fn is_active(&self) -> bool { self.0 } }
struct Monitor { spaces: [Workspace; 1], id: isize, desktop_reveal: Reveal }
impl Monitor {
    fn update_workspace_globals(&mut self, _: usize, _: ()) {
        if self.id == 2 { TARGET_GLOBALS.set(TARGET_GLOBALS.get() + 1); }
        effect("launcher-globals");
    }
    fn workspaces_mut(&mut self) -> &mut [Workspace] { &mut self.spaces }
    fn workspaces(&self) -> &[Workspace] { &self.spaces }
}
mod hypr {
    pub mod rules {
        use super::super::*;
        pub fn legacy_float_rule(w: Window) -> Option<bool> { Some(w.legacy_float) }
        pub fn open_floating_allows_window(_: Window) -> bool {
            if let Some(m) = RULE_MOVE.take() { PHYSICAL.set(m); }
            if RULE_REPLACE.get() { NATIVE_OWNER.set((42,26)); }
            true
        }
    }
    pub mod open_floating {
        use super::super::*;
        type OwnedHandle = bool;
        type PinnedExe = ();
        type Instant = u64;
        struct Clock;
        impl Clock { fn now() -> Instant { 1 } }
        fn alive(handle: &OwnedHandle) -> bool { *handle }
        fn physical_monitor(_: isize) -> isize { PHYSICAL.get() }
        fn eligible_wm(_: &WindowManager) -> bool { true }
        static SLOT: std::sync::Mutex<Option<Reservation>> = std::sync::Mutex::new(None);
        /* MAX_PENDING */
        /* CHOOSER_STATE */
        impl Root { fn still_owns(&self) -> bool { self.owner == NATIVE_OWNER.get() && alive(&self.child) && alive(&self.thread) } }
        impl Reservation {
            /* CHOOSER_LIVE */
            fn root(&self, event: WindowManagerEvent) -> Option<Root> {
                Some(Root { event, owner: NATIVE_OWNER.get(), child: true, thread: true })
            }
        }
        /* CHOOSER_LOGIC */
        /* CLAIM_RETURN */
        pub fn prepare(awaiting: bool) {
            *SLOT.lock().unwrap() = Some(Reservation { launcher:true, pid:41, earliest:0, image:(), expires:5,
                phase: if awaiting { Phase::AwaitingShell(Vec::new()) } else { Phase::Bound(true) } });
        }
        pub fn clear() { SLOT.lock().unwrap().take(); }
        pub fn pending() -> (usize, bool) {
            let guard = SLOT.lock().unwrap();
            match &guard.as_ref().unwrap().phase {
                Phase::AwaitingShell(q) => (q.len(), false),
                Phase::Refused(q) => (q.len(), true),
                _ => panic!("not pending"),
            }
        }
        pub fn bind_and_replay(wm: &mut WindowManager) {
            let pending = {
                let mut slot = SLOT.lock().unwrap();
                let reservation = slot.as_mut().unwrap();
                let exact = Some(true);
                /* BIND_AND_REPLAY */
        }
        pub fn receipt(wm: &WindowManager) -> (&'static str, bool) {
            let mut floated = false;
            let guard = SLOT.lock().unwrap();
            let reservation = guard.as_ref().unwrap();
            loop {
                /* READ_RECEIPT */
                break;
            }
            (if floated { "floated" } else { "unconfirmed" }, matches!(reservation.phase, Phase::Refused(_)))
        }
    }
    pub mod launch_workspace {
        pub fn existing_workspace_placement_failed(hwnd: isize, owner: super::super::Owner) {
            assert_eq!((hwnd, owner), (super::super::APP.hwnd, (41,25)));
            super::super::effect("launcher-unconfirmed");
        }
        pub fn exact_window_monitor(_: isize) -> isize { super::super::PHYSICAL.get() }
    }
}
mod quit { pub fn requested() -> bool { super::QUIT.get() } }
mod stackbar_manager { pub fn send_notification() { super::effect("stackbar"); } }
struct WindowManager {
    m: [Monitor; 2], chooser_grant: bool, work_area_offset: (), mouse_follows_focus: bool,
    selected: usize, foreground: Option<isize>, physical: usize, profile_float: bool, resize_center: bool,
    bounce: bool, early_bounce: bool, append: bool, replace: bool, take_foreground: bool, receipt_fresh: bool,
    source_append: bool, bounce_on_hide: bool, open_here: bool, uncloack_to_ignore: usize,
}
impl WindowManager {
    /* FOREGROUND */
    fn monitors_mut(&mut self) -> &mut [Monitor] { &mut self.m }
    fn monitors(&self) -> &[Monitor] { &self.m }
    fn focused_workspace_idx_for_monitor_idx(&self, _: usize) -> Result<usize> { Ok(0) }
    fn focus_existing_monitor(&mut self, monitor: usize) { self.selected = monitor; effect("model-focus"); }
    fn focused_workspace(&self) -> Result<&Workspace> { Ok(&self.m[0].spaces[0]) }
    fn update_focused_workspace(&mut self, _: bool, _: bool) -> Result<()> { effect("ordinary-update"); Ok(()) }
    fn update_focused_workspace_by_monitor_idx(&mut self, m: usize) -> Result<()> {
        if AT_FALLBACK.get() && self.m[m].spaces[0].contains_window(APP.hwnd) {
            effect("unowned-fallback-retile");
            let ws = &self.m[m].spaces[0];
            APP.set_position(&ws.latest_layout[ws.container_idx_for_window(APP.hwnd).unwrap()], false)?;
        }
        effect(if m == 1 { "destination-update" } else { "ordinary-update" }); Ok(())
    }
    fn admit(&mut self, window: Window, chooser_event: WindowManagerEvent, open_here: bool, profile_float: bool) -> Result<()> {
        assert_eq!(window, chooser_event.window());
        self.prepare_admission(open_here, profile_float);
        self.process_event(chooser_event)
    }
    fn prepare_admission(&mut self, open_here: bool, profile_float: bool) {
        self.open_here = open_here;
        self.profile_float = profile_float;
        if self.chooser_grant { hypr::open_floating::prepare(false); } else { hypr::open_floating::clear(); }
        PHYSICAL.set(self.physical as isize + 1);
        NATIVE_OWNER.set((41,25));
        NATIVE_FOREGROUND.set(self.foreground);
        FRESH_ACTIVATION.set(self.receipt_fresh);
        REFUSE.set(self.m[1].spaces[0].failed);
        BOUNCE.set(self.bounce);
        BOUNCE_BEFORE_READBACK.set(self.early_bounce);
        PEER_RECT.set(100);
        PEER_VISIBLE.set(true);
        BOUNCE_ON_HIDE.set(self.bounce_on_hide);
        TARGET_GLOBALS.set(0);
        REPLACE.set(self.replace);
        TAKE_FOREGROUND.set(self.take_foreground);
    }
    fn process_event(&mut self, original_event: WindowManagerEvent) -> Result<()> {
        let window = original_event.window();
        let (event, first_show) = match original_event {
            WindowManagerEvent::TopLevelObservation(kind, w, owner, _) => (WindowManagerEvent::Show(kind,w), Some(owner)),
            other => (other, None),
        };
        /* DEFER_CALL */
        /* IGNORE_UNCLOAK */ else if !self.m.iter().flat_map(|m| m.workspaces()).any(|w| w.contains_window(window.hwnd)) {
        let open_here = self.open_here;
        let existing_workspace_placement = open_here.then_some(((1, 0), (41, 25)));
        let focused_monitor_idx = if open_here { 1 } else { self.selected };
        let focused_workspace_idx = 0;
        let workspace_tiles = true;
        let behaviour = self.window_management_behaviour(focused_monitor_idx, focused_workspace_idx);
        /* FIRST_ADMISSION */
        }
        Ok(())
    }
    fn window_management_behaviour(&self, m: usize, _: usize) -> Behaviour {
        Behaviour {
            float_override: m == 1 && self.profile_float, floating_layer_override: false, current_behaviour: if if m == 1 { self.append } else { self.source_append } { WindowContainerBehaviour::Append } else { WindowContainerBehaviour::Create },
            float_override_placement: if self.resize_center { Placement::CenterAndResize } else { Placement::Center },
            floating_layer_placement: Placement::Center, float_rule_placement: Placement::Center,
        }
    }
}
fn manager(chooser_grant: bool) -> WindowManager {
    WindowManager {
        m: std::array::from_fn(|i| Monitor {spaces:[Workspace {tile:true, display:i as isize + 1, globals: Globals { work_area: Rect { left: 200 * i as i32, top: 10, right: 200, bottom: 160 } }, ..Default::default()}], id:i as isize + 1, desktop_reveal: Reveal(false)}),
        chooser_grant, work_area_offset: (), mouse_follows_focus: false,
        selected: 0, foreground: None, physical: 0, profile_float: false, resize_center: false,
        bounce: false, early_bounce: false, append: false, replace: false, take_foreground: false, receipt_fresh: true,
        source_append: false, bounce_on_hide: false, open_here: false, uncloack_to_ignore: 0,
    }
}
fn expected(base: &[&'static str], repair_only: &[&'static str]) -> Vec<&'static str> {
    base.iter().chain(if cfg!(repaired) && !cfg!(scoped_peer_turn) {repair_only} else {&[]}).copied().collect()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CenterFault { None, OwnerDuringMeasure, MoveDuringMeasure, MoveAfterWrite, NativeRefusal }
const APP: Window = Window { hwnd: 9, legacy_float: false };
const PEER: Window = Window { hwnd: 8, legacy_float: false };
const A_PEER: Window = Window { hwnd: 7, legacy_float: false };
const FIRST_PEER: Window = Window { hwnd: 6, legacy_float: false };
#[test]
fn chooser_app_preserves_both_its_rectangle_and_peer_tiles() -> Result<()> {
    let mut wm = manager(true);
    wm.m[0].spaces[0].new_container_for_window(PEER);
    wm.admit(APP, show(APP), false, false)?;
    assert_eq!(wm.m[0].spaces[0].floats.iter().copied().collect::<Vec<_>>(), [APP]);
    assert_eq!(wm.m[0].spaces[0].containers[0].windows, [PEER]);
    assert_eq!(effects(), ["chooser-claim"]);
    Ok(())
}
#[test]
fn chooser_does_not_refocus_an_empty_workspace_after_show_or_manage() -> Result<()> {
    for event in [show(APP), WindowManagerEvent::Manage(APP)] {
        let mut wm = manager(true);
        wm.admit(APP, event, false, false)?;
        assert_eq!(wm.m[0].spaces[0].floats.front(), Some(&APP));
        assert_eq!(effects(), ["chooser-claim"]);
    }
    Ok(())
}
#[test]
fn matching_legacy_center_beats_chooser_preservation() -> Result<()> {
    let mut wm = manager(true);
    let app = Window { legacy_float: true, ..APP };
    wm.admit(app, show(app), false, false)?;
    assert_eq!(wm.m[0].spaces[0].floats, [app]);
    assert_eq!(hypr::open_floating::receipt(&wm), ("unconfirmed", true));
    assert_eq!(effects(), ["chooser-claim", "center", "ordinary-update"]);
    Ok(())
}
#[test]
fn matched_center_also_wins_if_manage_arrives_before_show() -> Result<()> {
    let mut wm = manager(true);
    let app = Window { legacy_float: true, ..APP };
    wm.admit(app, WindowManagerEvent::Manage(app), false, false)?;
    wm.process_event(show(app))?;
    assert_eq!(wm.m[0].spaces[0].floats, [app]);
    assert_eq!(hypr::open_floating::receipt(&wm), ("unconfirmed", true));
    assert_eq!(effects(), ["chooser-claim", "center", "ordinary-update"]);
    Ok(())
}
#[test]
fn ordinary_ungranted_show_still_tiles_and_focuses() -> Result<()> {
    let mut wm = manager(false);
    wm.admit(APP, show(APP), false, false)?;
    assert_eq!(wm.m[0].spaces[0].containers[0].windows, [APP]);
    assert_eq!(effects(), ["chooser-claim", "ordinary-update", "focus"]);
    Ok(())
}
#[test]
fn ordinary_launcher_uses_only_its_exact_target_and_tile_writer() -> Result<()> {
    let mut wm = manager(true); // A separate chooser is also waiting.
    wm.m[0].spaces[0].new_container_for_window(PEER);
    wm.admit(APP, show(APP), true, false)?;
    assert_eq!(wm.selected, 0, "background Show must not claim native foreground");
    assert_eq!(wm.m[0].spaces[0].containers[0].windows, [PEER]);
    assert_eq!(wm.m[1].spaces[0].containers[0].windows, [APP]);
    assert_eq!(effects(), expected(&["launcher-globals", "launcher-write"], &["peer-layout"]));
    Ok(())
}
#[test]
fn foreground_first_reconciles_model_without_claiming_native_focus() -> Result<()> {
    let mut wm = manager(false);
    wm.physical = 1;
    wm.foreground = Some(APP.hwnd);
    wm.admit(APP, WindowManagerEvent::TopLevelObservation(WinEvent::SystemForeground, APP, (41,25), 7), true, false)?;
    assert_eq!(wm.m[1].spaces[0].containers[0].windows, [APP]);
    assert_eq!(wm.selected, 1, "consumed native foreground was never reconciled");
    let mut expected = expected(&["launcher-globals", "launcher-write"], &["peer-layout"]);
    expected.push("model-focus");
    assert_eq!(effects(), expected);
    Ok(())
}
#[cfg(repaired)]
#[test]
fn changed_foreground_or_retired_receipt_cannot_claim_the_model() -> Result<()> {
    for take_foreground in [true, false] {
        let mut wm = manager(false);
        wm.physical = 1;
        wm.foreground = Some(APP.hwnd);
        wm.take_foreground = take_foreground;
        wm.receipt_fresh = take_foreground;
        wm.admit(APP, WindowManagerEvent::TopLevelObservation(WinEvent::SystemForeground, APP, (41,25), 7), true, false)?;
        assert_eq!(wm.m[1].spaces[0].containers[0].windows, [APP]);
        assert_eq!(wm.selected, 0);
        assert_eq!(effects(), expected(&["launcher-globals", "launcher-write"], &["peer-layout"]));
    }
    Ok(())
}
#[test]
fn refused_inline_tile_falls_back_without_destination_membership() -> Result<()> {
    let mut wm = manager(false);
    wm.m[0].spaces[0].new_container_for_window(A_PEER);
    wm.m[1].spaces[0].failed = true;
    wm.admit(APP, show(APP), true, false)?;
    assert!(wm.m[1].spaces[0].containers.is_empty(), "refused write published a ghost destination tile");
    assert_eq!(wm.m[0].spaces[0].containers.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), [A_PEER, APP]);
    assert_eq!(effects(), ["launcher-globals", "launcher-write", "launcher-unconfirmed", "launcher-globals", "a-child-write", "a-peer-write"]);
    Ok(())
}
#[test]
fn profile_float_is_not_confirmed_by_the_ordinary_tile_grant() -> Result<()> {
    let mut wm = manager(false);
    wm.physical = 1;
    wm.admit(APP, show(APP), true, true)?;
    assert_eq!(wm.m[1].spaces[0].floats.front(), Some(&APP));
    let seen = effects();
    assert_eq!(seen.iter().filter(|&&e| e == "center").count(), 1, "configured center was skipped: {seen:?}");
    assert!(!seen.contains(&"launcher-write"));
    Ok(())
}
#[cfg(repaired)]
#[test]
fn replacement_during_the_inline_write_has_no_membership_or_fallback() -> Result<()> {
    let mut wm = manager(false);
    wm.replace = true;
    wm.admit(APP, show(APP), true, false)?;
    assert!(wm.m.iter().all(|m| m.spaces[0].containers.is_empty()));
    assert_eq!(effects(), ["launcher-globals", "launcher-write", "launcher-unconfirmed"]);
    Ok(())
}
#[cfg(scoped_peer_turn)]
#[test]
fn append_refusal_never_touches_b_and_uses_the_actual_workspace_policy_once() -> Result<()> {
    for source_append in [false, true] {
        let mut wm = manager(true); // Unrelated chooser grant must not be spent.
        wm.append = true;
        wm.source_append = source_append;
        wm.bounce_on_hide = true;
        let source_peer = Window { hwnd: 7, legacy_float: false };
        wm.m[0].spaces[0].new_container_for_window(source_peer);
        wm.m[1].spaces[0].new_container_for_window(PEER);
        wm.foreground = Some(source_peer.hwnd);
        wm.admit(APP, show(APP), true, false)?;
        assert_eq!(TARGET_GLOBALS.get(), 0, "stacking request entered the captured destination");
        assert_eq!((PEER_RECT.get(), PEER_VISIBLE.get()), (100, true));
        assert_eq!(wm.m[1].spaces[0].containers.len(), 1);
        assert_eq!(wm.m[1].spaces[0].containers[0].windows, [PEER]);
        let a = &wm.m[0].spaces[0];
        if source_append {
            assert_eq!(a.containers.len(), 1);
            assert_eq!(a.containers[0].windows, [source_peer, APP]);
        } else {
            assert_eq!(a.containers.len(), 2);
            assert_eq!(a.containers[0].windows, [source_peer]);
            assert_eq!(a.containers[1].windows, [APP]);
        }
        assert_eq!(wm.selected, 0);
        assert_eq!(NATIVE_FOREGROUND.get(), Some(source_peer.hwnd));
        assert_eq!(PHYSICAL.get(), 1);
        let seen = effects();
        assert_eq!(seen, if source_append {
            vec!["launcher-unconfirmed", "launcher-globals", "ordinary-update", "stackbar"]
        } else {
            vec!["launcher-unconfirmed", "launcher-globals", "a-child-write", "a-peer-write"]
        });
    }
    Ok(())
}
#[cfg(repaired)]
#[test]
fn late_move_during_split_restores_b_peer_rectangle() -> Result<()> {
    let mut wm = manager(false);
    wm.m[1].spaces[0].new_container_for_window(PEER);
    wm.bounce = true;
    wm.admit(APP, show(APP), true, false)?;
    assert_eq!(PHYSICAL.get(), 1);
    assert_eq!((PEER_RECT.get(), PEER_VISIBLE.get()), (100, true), "late move left B peer geometry or visibility speculative");
    assert_eq!(wm.m[1].spaces[0].containers.len(), 1);
    assert_eq!(wm.m[1].spaces[0].containers[0].windows, [PEER]);
    assert_eq!(wm.m[0].spaces[0].containers[0].windows, [APP]);
    assert_eq!(wm.selected, 0);
    let seen = effects();
    assert_eq!(seen.iter().filter(|&&e| e == "launcher-write").count(), 1);
    assert_eq!(seen.iter().filter(|&&e| e == "a-child-write").count(), 1);
    assert!(seen.contains(&"launcher-unconfirmed"));
    assert!(!seen.contains(&"focus") && !seen.contains(&"model-focus"));
    assert_eq!(seen, ["launcher-globals", "launcher-write", "peer-layout", "peer-rollback",
                      "launcher-unconfirmed", "launcher-globals", "a-child-write"]);
    Ok(())
}#[cfg(repaired)]
#[test]
fn precommit_bounce_never_writes_peer_rectangle_or_visibility() -> Result<()> {
    let mut wm = manager(false);
    wm.m[1].spaces[0].new_container_for_window(PEER);
    wm.early_bounce = true;
    wm.admit(APP, show(APP), true, false)?;
    assert_eq!(wm.m[1].spaces[0].containers[0].windows, [PEER]);
    assert_eq!(wm.m[0].spaces[0].containers[0].windows, [APP]);
    assert_eq!((PEER_RECT.get(), PEER_VISIBLE.get()), (100, true));
    assert_eq!(effects(), ["launcher-globals", "launcher-write", "launcher-unconfirmed", "launcher-globals", "a-child-write"]);
    Ok(())
}
#[cfg(repaired)]
#[test]
fn genuine_foreground_also_selects_the_ordinary_float_fallback() -> Result<()> {
    for (captured, current, selected) in [((41,25), APP.hwnd, 1), ((42,26), APP.hwnd, 0), ((41,25), PEER.hwnd, 0)] {
        let mut wm = manager(false);
        wm.physical = 1;
        wm.foreground = Some(current);
        wm.admit(APP, WindowManagerEvent::TopLevelObservation(WinEvent::SystemForeground, APP, captured, 7), true, true)?;
        assert_eq!(wm.m[1].spaces[0].floats.front(), Some(&APP));
        assert_eq!(wm.selected, selected, "configured float lost or stole genuine foreground");
        let seen = effects();
        assert_eq!(seen[..4], ["launcher-unconfirmed", "launcher-globals", "center", "destination-update"]);
        assert!(!seen.contains(&"focus"));
    }
    Ok(())
}
#[cfg(repaired)]
#[test]
fn unrelated_manage_still_bypasses_legacy_floating() -> Result<()> {
    let mut wm = manager(false);
    let app = Window { legacy_float: true, ..APP };
    wm.admit(app, WindowManagerEvent::Manage(app), false, false)?;
    assert_eq!(wm.m[0].spaces[0].containers[0].windows, [app]);
    assert_eq!(effects(), ["chooser-claim", "ordinary-update", "focus"]);
    Ok(())
}
#[test]
fn review_held_uncloak_then_native_show_admits_after_one_ignore() -> Result<()> {
    use hypr::open_floating as chooser;
    let mut wm = manager(false);
    wm.prepare_admission(false, false);
    wm.uncloack_to_ignore = 1;
    chooser::prepare(true);
    let uncloak = WindowManagerEvent::Uncloak(WinEvent::ObjectUncloaked, APP);
    let native_show = WindowManagerEvent::TopLevelObservation(WinEvent::ObjectShow, APP, (41,25), 0);
    for event in [uncloak, uncloak, native_show, show(APP)] { wm.process_event(event)?; }
    assert_eq!(wm.uncloack_to_ignore, 1);
    assert!(effects().is_empty());
    let queued = chooser::pending();
    chooser::bind_and_replay(&mut wm);
    assert_eq!(wm.uncloack_to_ignore, 0);
    assert_eq!(wm.m[0].spaces[0].floats, [APP], "held Show lost after ignored Uncloak");
    assert_eq!(queued, (2, false), "same normalized kind must still deduplicate");
    assert_eq!(chooser::receipt(&wm), ("floated", false));
    assert_eq!(effects(), ["chooser-claim"]);
    Ok(())
}

#[test]
fn review_pending_capacity_refuses_without_granting_held_or_later_windows() -> Result<()> {
    use hypr::open_floating as chooser;
    let mut wm = manager(false);
    wm.prepare_admission(false, false);
    chooser::prepare(true);
    for hwnd in 20..28 {
        let w = Window { hwnd, ..APP };
        for _ in 0..2 { wm.process_event(show(w))?; }
    }
    assert_eq!(chooser::pending(), (8, false));
    let overflow = Window { hwnd: 28, ..APP };
    wm.process_event(show(overflow))?;
    assert_eq!(chooser::pending(), (8, true));
    assert!(wm.m[0].spaces[0].contains_window(overflow.hwnd));
    chooser::bind_and_replay(&mut wm);
    wm.process_event(show(APP))?;
    assert_eq!(chooser::receipt(&wm), ("unconfirmed", true));
    assert!(wm.m[0].spaces[0].floats.is_empty());
    assert_eq!(wm.m[0].spaces[0].containers.len(), 10);
    Ok(())
}

#[test]
fn review_monitor_changes_inside_rule_turn_use_one_fresh_ordinary_route() -> Result<()> {
    use hypr::open_floating as chooser;
    let mut wm = manager(true);
    wm.prepare_admission(false, true); // Actual monitor B uses ordinary, centered floats.
    RULE_MOVE.set(Some(2));
    wm.process_event(show(APP))?;
    wm.process_event(show(APP))?;
    assert_eq!(wm.selected, 0, "falling back must not select the physical monitor");
    assert_eq!(PHYSICAL.get(), 2);
    assert!(!wm.m[0].spaces[0].contains_window(APP.hwnd), "stale A membership survived rule-time move");
    assert_eq!(wm.m[1].spaces[0].floats, [APP]);
    assert_eq!(chooser::receipt(&wm), ("unconfirmed", true));
    let seen = effects();
    assert_eq!(seen.iter().filter(|&&e| e == "destination-update").count(), 1, "{seen:?}");
    assert_eq!(seen.iter().filter(|&&e| e == "center").count(), 1, "{seen:?}");
    assert!(!seen.contains(&"focus") && !seen.contains(&"launcher-write"));
    Ok(())
}

#[test]
fn review_stable_rule_turn_adds_only_float_membership() -> Result<()> {
    let mut wm = manager(true);
    wm.prepare_admission(false, false);
    wm.process_event(show(APP))?;
    assert_eq!(hypr::open_floating::receipt(&wm), ("floated", false));
    assert_eq!(wm.m[0].spaces[0].floats, [APP]);
    assert_eq!(effects(), ["chooser-claim"]);
    Ok(())
}

#[test]
fn review_owner_changes_inside_rule_turn_do_not_admit_replacement() -> Result<()> {
    let mut wm = manager(true);
    wm.prepare_admission(false, false);
    RULE_REPLACE.set(true);
    wm.process_event(WindowManagerEvent::TopLevelObservation(WinEvent::ObjectShow, APP, (41,25), 0))?;
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)), "replacement admitted as ordinary window");
    assert_eq!(hypr::open_floating::receipt(&wm), ("unconfirmed", true));
    assert_eq!(effects(), ["chooser-claim"]);
    Ok(())
}

#[test]
fn review_peer_replaced_during_plan_aborts_before_first_native_write() -> Result<()> {
    for arrives_on_b in [false, true] {
        let mut wm = manager(false);
        wm.physical = usize::from(arrives_on_b);
        wm.m[1].spaces[0].new_container_for_window(PEER);
        PEER_SWAP.set(1);
        wm.admit(APP, show(APP), true, false)?;
        assert_eq!(PEER_OWNER.get(), (52,62));
        let seen = effects();
        assert!(!seen.contains(&"replacement-write") && !seen.contains(&"launcher-write"), "stale peer plan obtained native effects: {seen:?}");
        assert_eq!((PEER_RECT.get(), PEER_VISIBLE.get()), (100,true));
        assert!(!wm.m[1].spaces[0].contains_window(APP.hwnd));
        assert_eq!(wm.m[0].spaces[0].contains_window(APP.hwnd), !arrives_on_b);
        assert!(seen.contains(&"launcher-unconfirmed") && !seen.contains(&"destination-update"));
        PEER_OWNER.set((51,61));
    }
    Ok(())
}

#[test]
fn review_peer_replaced_during_child_write_refuses_before_peer_effects() -> Result<()> {
    assert_peer_replacement_refusal(2, false)
}

#[test]
fn review_peer_replaced_after_its_owned_write_refuses_destination_commit() -> Result<()> {
    assert_peer_replacement_refusal(3, true)
}

fn assert_peer_replacement_refusal(frame: u8, wrote_to_original: bool) -> Result<()> {
    let mut wm = manager(false);
    wm.m[1].spaces[0].new_container_for_window(PEER);
    PEER_SWAP.set(frame);
    wm.admit(APP, show(APP), true, false)?;
    assert_eq!(PEER_OWNER.get(), (52,62));
    assert!(!wm.m[1].spaces[0].contains_window(APP.hwnd), "replaced peer permitted destination commit or fallback layout");
    let seen = effects();
    assert!(seen.contains(&"launcher-write") && seen.contains(&"launcher-unconfirmed"), "{seen:?}");
    assert!(!seen.contains(&"replacement-write") && !seen.contains(&"peer-rollback") && !seen.contains(&"destination-update"), "{seen:?}");
    assert_eq!(seen.contains(&"peer-layout"), wrote_to_original);
    assert_eq!((PEER_RECT.get(), PEER_VISIBLE.get()), (144, true));
    Ok(())
}

#[test]
fn review_stable_peer_commits_owned_create_without_visibility_or_focus() -> Result<()> {
    let mut wm = manager(false);
    wm.m[1].spaces[0].new_container_for_window(PEER);
    wm.admit(APP, show(APP), true, false)?;
    assert_eq!(wm.m[1].spaces[0].containers[0].windows, [PEER]);
    assert_eq!(wm.m[1].spaces[0].containers[1].windows, [APP]);
    assert_eq!((PHYSICAL.get(), PEER_RECT.get(), PEER_VISIBLE.get()), (2, 50, true));
    assert_eq!(effects(), ["launcher-globals", "launcher-write", "peer-layout"]);
    Ok(())
}

#[test]
fn custody_chooser_center_refuses_replacement_during_measurement() -> Result<()> {
    assert_center_owner_replacement(false)
}

#[test]
fn custody_open_here_center_refuses_replacement_during_measurement() -> Result<()> {
    assert_center_owner_replacement(true)
}

fn assert_center_owner_replacement(open_here: bool) -> Result<()> {
    let mut wm = manager(!open_here);
    if open_here { wm.physical = 1; }
    wm.prepare_admission(open_here, true);
    if !open_here { RULE_MOVE.set(Some(2)); }
    CENTER_FAULT.set(CenterFault::OwnerDuringMeasure);
    let _ = wm.process_event(show(APP));
    let seen = effects();
    assert_eq!(NATIVE_OWNER.get(), (42,26), "controlled measurement was not reached");
    assert!(!seen.contains(&"replacement-center"), "ordinary center issued geometry to a replacement: {seen:?}");
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)), "replacement left a managed slot");
    if !open_here { assert_eq!(hypr::open_floating::receipt(&wm), ("unconfirmed", true)); }
    Ok(())
}

#[test]
fn custody_center_checks_display_at_actual_write() -> Result<()> {
    assert_center_move(CenterFault::MoveDuringMeasure)
}

#[test]
fn custody_center_checks_display_after_write_before_membership() -> Result<()> {
    assert_center_move(CenterFault::MoveAfterWrite)
}

fn assert_center_move(fault: CenterFault) -> Result<()> {
    let mut wm = manager(true);
    wm.prepare_admission(false, true);
    RULE_MOVE.set(Some(2));
    CENTER_FAULT.set(fault);
    let _ = wm.process_event(show(APP));
    assert_eq!(PHYSICAL.get(), 1);
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)), "float committed at stale display after {fault:?}");
    let seen = effects();
    assert_eq!(seen.contains(&"center"), fault == CenterFault::MoveAfterWrite);
    assert!(!seen.contains(&"destination-update") && !seen.contains(&"focus"));
    Ok(())
}

#[test]
fn custody_native_center_refusal_does_not_transfer_grant_to_same_owner_sibling() -> Result<()> {
    let mut wm = manager(true);
    wm.prepare_admission(false, true);
    RULE_MOVE.set(Some(2));
    CENTER_FAULT.set(CenterFault::NativeRefusal);
    let _ = wm.process_event(show(APP));
    assert!(effects().contains(&"center-refused"));
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)), "refused center leaked membership");
    assert_eq!(hypr::open_floating::receipt(&wm), ("unconfirmed", true));
    let sibling = Window { hwnd: 10, ..APP };
    assert_eq!(WindowsApi::window_thread_process_id(sibling.hwnd), (41,25));
    PHYSICAL.set(1); // The sibling is an ordinary A root with the same native owner.
    wm.process_event(show(sibling))?;
    let seen = effects();
    assert!(wm.m[0].spaces[0].contains_window(sibling.hwnd));
    assert!(wm.m.iter().all(|m| m.spaces[0].floats.is_empty()));
    assert!(!seen.contains(&"center") && !seen.contains(&"launcher-write"));
    assert_eq!(hypr::open_floating::receipt(&wm), ("unconfirmed", true));
    Ok(())
}

#[test]
fn custody_center_busy_lane_does_not_defer_or_publish() -> Result<()> {
    let mut wm = manager(true);
    wm.prepare_admission(false, true);
    RULE_MOVE.set(Some(2));
    let before = CENTER_WRITES.load(Ordering::SeqCst);
    placement_lane::try_inline(APP.hwnd, || wm.process_event(show(APP))).expect("fixture owns the lane")?;
    placement_lane::settled(APP.hwnd).recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)), "busy center published membership");
    assert_eq!(CENTER_WRITES.load(Ordering::SeqCst), before, "a delayed center escaped after refusal");
    assert_eq!(hypr::open_floating::receipt(&wm), ("unconfirmed", true));
    assert!(!effects().contains(&"center"));
    Ok(())
}

#[test]
fn custody_center_preserves_configured_size_and_monitor_work_area() -> Result<()> {
    for resize in [false, true] {
        let mut wm = manager(true);
        wm.resize_center = resize;
        wm.prepare_admission(false, true);
        RULE_MOVE.set(Some(2));
        CENTER_RECT.set(None);
        wm.process_event(show(APP))?;
        assert_eq!(wm.m[1].spaces[0].floats, [APP]);
        assert_eq!(CENTER_RECT.get(), Some(if resize {
            Rect {left: 247, top: 50, right: 106, bottom: 80}
        } else { Rect {left: 268, top: 66, right: 64, bottom: 48} }));
        assert!(!effects().contains(&"focus"));
    }
    Ok(())
}

#[test]
fn custody_child_leaves_during_final_peer_owner_sweep_before_destination_commit() -> Result<()> {
    let mut wm = manager(false);
    wm.m[1].spaces[0].new_container_for_window(PEER);
    SWEEP_MOVE.set(true);
    wm.admit(APP, show(APP), true, false)?;
    assert_eq!(PHYSICAL.get(), 1);
    assert!(!wm.m[1].spaces[0].contains_window(APP.hwnd), "final peer sweep left false destination membership");
    assert!(wm.m[0].spaces[0].contains_window(APP.hwnd));
    assert_eq!((PEER_RECT.get(), PEER_VISIBLE.get()), (100,true));
    assert_eq!(effects(), ["launcher-globals", "launcher-write", "peer-layout", "final-peer-sweep", "peer-rollback", "launcher-unconfirmed", "launcher-globals", "a-child-write"]);
    Ok(())
}

fn split_fixture(fault: u8) -> WindowManager {
    let mut wm = manager(false);
    wm.m[1].spaces[0].new_container_for_window(PEER);
    let a = &mut wm.m[0].spaces[0];
    a.new_container_for_window(A_PEER);
    a.layout = Layout::Default(DefaultLayout::BSP);
    a.layout_options = Some(LayoutOptions { dwindle: Some(DwindleLayoutOptions::default()) });
    a.latest_layout = vec![Rect { left:0, top:0, right:100, bottom:80 }];
    SWEEP_MOVE.set(true);
    DO_FALLBACK_PROBE.set(true);
    FALLBACK_FAULT.set(fault);
    wm
}

#[test]
fn split_custody_route_changes_inside_fallback_cursor_read() -> Result<()> { assert_split_refused(1) }

#[test]
fn split_custody_owner_changes_inside_fallback_cursor_read() -> Result<()> { assert_split_refused(2) }

#[test]
fn split_custody_route_changes_at_fallback_native_writer() -> Result<()> { assert_split_refused(3) }

fn assert_split_refused(fault: u8) -> Result<()> {
    let mut wm = split_fixture(fault);
    let prior = wm.m[0].spaces[0].latest_layout.clone();
    let a_id = wm.m[0].spaces[0].containers[0].id.clone();
    assert!(dwindle_tree::project_layout(std::slice::from_ref(&a_id), &prior[0], 0, dwindle_tree::Params { multiplier: 1.0, default_ratio: 0.5 }).is_none());
    wm.admit(APP, show(APP), true, false)?;
    assert_eq!(MEASURE_READS.get(), 2, "must execute both real cursor calls in the populated fallback split");
    let seen = effects();
    assert!(seen.contains(&"fallback-cursor") && seen.contains(&"final-peer-sweep") && seen.contains(&"peer-rollback"));
    if fault == 3 { assert!(seen.contains(&"fallback-native-observation"), "writer observation not reached: {seen:?}"); }
    assert!(!wm.m.iter().any(|m| m.spaces[0].contains_window(APP.hwnd)), "stale fallback reached publication: {seen:?}");
    assert_eq!(NATIVE_OWNER.get(), if fault == 2 {(42,26)} else {(41,25)});
    assert_eq!(PHYSICAL.get(), if fault == 2 {1} else {2});
    assert_eq!(wm.m[0].spaces[0].latest_layout, prior);
    assert_eq!(wm.m[0].spaces[0].resize_dimensions, [None]);
    assert_eq!(wm.m[0].spaces[0].focus, 0);
    assert!(dwindle_tree::project_layout(&[a_id], &prior[0], 0, dwindle_tree::Params { multiplier: 1.0, default_ratio: 0.5 }).is_none(), "refusal published a global dwindle tree");
    assert_eq!((A_PEER_RECT.get(), PEER_RECT.get(), PEER_VISIBLE.get()), (100,100,true));
    assert!(!seen.iter().any(|s| ["a-child-write", "a-peer-write", "unowned-fallback-retile", "ordinary-update", "focus", "model-focus"].contains(s)));
    Ok(())
}

#[test]
fn split_custody_does_not_retile_a_live_reveal_visit() -> Result<()> {
    let mut wm = split_fixture(0);
    wm.m[0].desktop_reveal = Reveal(true);
    wm.admit(APP, show(APP), true, false)?;
    assert!(wm.m[0].desktop_reveal.is_active());
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)));
    assert_eq!(MEASURE_READS.get(), 0);
    let seen = effects();
    assert!(seen.contains(&"peer-rollback"));
    assert!(!seen.contains(&"a-child-write") && !seen.contains(&"a-peer-write"));
    Ok(())
}

#[test]
fn split_custody_stable_a_uses_measured_edge_and_one_owned_retile() -> Result<()> {
    let mut wm = split_fixture(0);
    wm.admit(APP, show(APP), true, false)?;
    let a = &wm.m[0].spaces[0];
    assert_eq!(MEASURE_READS.get(), 2);
    assert_eq!(a.containers.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), [APP, A_PEER]);
    assert_eq!(a.latest_layout[0].right, 50);
    assert_eq!(a.latest_layout[1].left, 50);
    assert_eq!(a.focus, 0);
    let ids = a.containers.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    assert_eq!(dwindle_tree::project_layout(&ids, &Rect {left:0,top:0,right:100,bottom:80}, 0,
        dwindle_tree::Params {multiplier:1.0, default_ratio:0.5}), Some(a.latest_layout.clone()));
    assert!(!wm.m[1].spaces[0].contains_window(APP.hwnd));
    assert_eq!((PHYSICAL.get(), PEER_RECT.get(), PEER_VISIBLE.get()), (1,100,true));
    let seen = effects();
    assert_eq!(seen.iter().filter(|&&s| s == "a-child-write").count(), 1, "{seen:?}");
    assert_eq!(seen.iter().filter(|&&s| s == "a-peer-write").count(), 1, "{seen:?}");
    assert!(!seen.contains(&"unowned-fallback-retile"));
    Ok(())
}

#[test]
fn peer_writer_fallback_move_in_frame_measurement_never_writes_peer_or_inverse() -> Result<()> {
    let mut wm = split_fixture(0);
    let before = wm.m[0].spaces[0].latest_layout.clone();
    let id = wm.m[0].spaces[0].containers[0].id.clone();
    MOVE_IN_SHADOW_OF.set(Some(A_PEER.hwnd));
    wm.admit(APP, show(APP), true, false)?;
    let seen = effects();
    let between = seen.split(|&step| step == "a-child-write").nth(1).expect("A child write not reached");
    assert!(between.contains(&"move-in-peer-shadow"), "A peer frame measurement not reached: {seen:?}");
    assert!(!seen.contains(&"a-peer-write") && !seen.contains(&"a-peer-inverse"), "refused A peer was written: {seen:?}");
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)));
    assert_eq!(wm.m[0].spaces[0].latest_layout, before);
    assert!(dwindle_tree::project_layout(&[id], &before[0], 0, dwindle_tree::Params { multiplier:1.0, default_ratio:0.5 }).is_none());
    assert_eq!((PHYSICAL.get(), A_PEER_RECT.get(), PEER_RECT.get(), PEER_VISIBLE.get()), (2,100,100,true));
    assert!(!seen.iter().any(|s| ["unowned-fallback-retile", "ordinary-update", "destination-update", "focus", "model-focus"].contains(s)));
    Ok(())
}

#[test]
fn peer_writer_destination_move_in_frame_measurement_uses_same_guard() -> Result<()> {
    let mut wm = manager(false);
    wm.m[1].spaces[0].new_container_for_window(PEER);
    MOVE_IN_SHADOW_OF.set(Some(PEER.hwnd));
    wm.admit(APP, show(APP), true, false)?;
    let seen = effects();
    assert!(seen.starts_with(&["launcher-globals", "launcher-write", "move-in-peer-shadow"]), "{seen:?}");
    assert!(!seen.contains(&"peer-layout") && !seen.contains(&"peer-rollback"), "refused destination peer was written: {seen:?}");
    assert!(!wm.m[1].spaces[0].contains_window(APP.hwnd));
    assert!(wm.m[0].spaces[0].contains_window(APP.hwnd));
    assert_eq!((PHYSICAL.get(), PEER_RECT.get(), PEER_VISIBLE.get()), (1,100,true));
    assert_eq!(seen, ["launcher-globals", "launcher-write", "move-in-peer-shadow", "launcher-unconfirmed", "launcher-globals", "a-child-write"]);
    Ok(())
}

#[test]
fn peer_writer_revoked_consent_at_frame_measurement_does_not_enroll_inverse() -> Result<()> {
    let mut wm = split_fixture(0);
    QUIT_IN_A_PEER_SHADOW.set(true);
    wm.admit(APP, show(APP), true, false)?;
    let seen = effects();
    assert!(seen.ends_with(&["a-child-write", "quit-in-peer-shadow"]), "pre-call refusal must not enroll an inverse: {seen:?}");
    assert_eq!((PHYSICAL.get(), A_PEER_RECT.get()), (1, 100));
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)));
    Ok(())
}

fn two_peer_split_fixture() -> WindowManager {
    let mut wm = split_fixture(0);
    let a = &mut wm.m[0].spaces[0];
    a.layout = Layout::Other;
    a.latest_layout.clear();
    a.new_container_for_window(FIRST_PEER);
    a.containers.swap(0, 1);
    a.layout = Layout::Default(DefaultLayout::BSP);
    a.latest_layout = vec![Rect {left:0,top:0,right:50,bottom:80}, Rect {left:50,top:0,right:50,bottom:80}];
    wm
}

#[test]
fn peer_writer_pre_call_refusal_restores_only_earlier_attempts() -> Result<()> {
    let mut wm = two_peer_split_fixture();
    MOVE_IN_SHADOW_OF.set(Some(A_PEER.hwnd));
    wm.admit(APP, show(APP), true, false)?;
    let seen = effects();
    let at = seen.iter().position(|&step| step == "first-peer-write").expect("earlier peer was not written");
    assert_eq!(&seen[at..], ["first-peer-write", "move-in-peer-shadow", "first-peer-inverse"]);
    assert_eq!((FIRST_PEER_RECT.get(), A_PEER_RECT.get()), (120,100));
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)));
    Ok(())
}

#[test]
fn peer_writer_native_error_restores_the_attempt_and_earlier_peers() -> Result<()> {
    let mut wm = two_peer_split_fixture();
    FAIL_A_PEER_WRITE.set(true);
    wm.admit(APP, show(APP), true, false)?;
    let seen = effects();
    let at = seen.iter().position(|&step| step == "first-peer-write").expect("earlier peer was not written");
    assert_eq!(&seen[at..], ["first-peer-write", "a-peer-write", "a-peer-ambiguous-error", "a-peer-inverse", "first-peer-inverse"]);
    assert_eq!((FIRST_PEER_RECT.get(), A_PEER_RECT.get()), (120,100));
    assert!(wm.m.iter().all(|m| !m.spaces[0].contains_window(APP.hwnd)));
    Ok(())
}

'''
assert fixture.count('/* FIRST_ADMISSION */') == 1
with tempfile.TemporaryDirectory(prefix='aether-first-admission-') as td:
    path = Path(td)
    outcome = 'Claim' if 'enum Claim' in chooser_logic else 'bool'
    claim = """pub(crate) fn claim(wm: &WindowManager, e: WindowManagerEvent, o: WindowManagerEvent, m: usize, s: usize, permits: bool) -> Option<OUTCOME> {
        effect("chooser-claim"); claim_inner(wm,e,o,m,s,permits)
    }""".replace('OUTCOME', outcome)
    generated = (fixture.replace('/* FIRST_ADMISSION */', body).replace('/* CLAIM_RETURN */', claim)
                 .replace('/* INSERTION */', insertion).replace('/* DWINDLE */', tree)
                 .replace('/* GEOMETRY */', geometry).replace('/* FOREGROUND */', foreground)
                 .replace('/* API_BODY */', api_body)
                 .replace('/* CENTER */', center)
                 .replace('/* ORDINARY_SUBMIT */', ordinary_submit)
                 .replace('/* PLAN */', '#[derive(Clone, Copy)]\n' + plan if plan else '')
                 .replace('/* LANE */', f'#[path = "{lanes}"] mod placement_lane;' if plan else '')
                 .replace('/* MAX_PENDING */', max_pending)
                 .replace('/* CHOOSER_STATE */', chooser_state)
                 .replace('/* CHOOSER_LIVE */', chooser_live.replace('Instant::now()', 'Clock::now()'))
                 .replace('/* CHOOSER_LOGIC */', chooser_logic.replace('Instant::now()', 'Clock::now()'))
                 .replace('/* DEFER_CALL */', defer_call)
                 .replace('/* IGNORE_UNCLOAK */', ignore_uncloak)
                 .replace('/* BIND_AND_REPLAY */', bind_and_replay)
                 .replace('/* READ_RECEIPT */', read_receipt))
    (path/'fixture.rs').write_text(generated)
    exe = path/('fixture.exe' if os.name == 'nt' else 'fixture')
    subprocess.run(['rustc', '--edition=2024', '--test', '-Awarnings', *(['--cfg', 'repaired'] if repair else []), *(['--cfg', 'scoped_peer_turn'] if plan else []), *(['--cfg', 'guarded_split'] if 'struct FirstTilePlan' in plan else []), str(path/'fixture.rs'), '-o', str(exe)], check=True)
    # The facade reuses the same HWNDs; the extracted native lanes are global.
    subprocess.run([str(exe), "--test-threads=1", *os.environ.get("AETHER_TEST_FILTER", "").split()], check=True)
