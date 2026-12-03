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
api_body = api[api.index(api_start):api.index('    fn position_window_now(')] if api_start in api else ''
plan = native[native.index("struct LauncherTile<'a>"):native.index('#[allow(clippy::struct_field_names)]')] if api_body else ''
lanes = root / 'aetherwm/komorebi/src/placement_lane.rs'
if repair:
    body = "'admit_first: {\n" + body + '\n}'
    geometry = native[native.index('    pub(crate) fn admit_launcher_tile('):native.index('    pub(crate) fn update_launcher_tiles(')]
    foreground = source[source.index('    fn reconcile_first_launcher_foreground('):source.index('    fn launcher_observation(')]

fixture = r'''
extern crate self as tracing;
extern crate self as eyre;
extern crate self as workspace;
extern crate self as windows_api;
type LauncherPeerPlacement = (isize, (u32,u32), Rect);
use std::collections::HashMap;
#[macro_export]
macro_rules! info { ($($anything:tt)*) => {{}} }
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
#[derive(Clone, Copy, PartialEq)]
struct Rect(isize);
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
}
struct WindowsApi;
impl WindowsApi {
    /* API_BODY */
    fn window_thread_process_id(hwnd: isize) -> Owner { if hwnd == PEER.hwnd { PEER_OWNER.get() } else { NATIVE_OWNER.get() } }
    fn window_rect(hwnd: isize) -> Result<Rect> { assert_eq!(hwnd, PEER.hwnd); Ok(Rect(PEER_RECT.get() as isize)) }
    fn position_window_owned_now(hwnd: isize, rect: &Rect, top: bool, expected: Option<(Owner, &dyn Fn() -> bool)>) -> Result<()> {
        assert!(!top);
        let (owner, consent) = expected.expect("owned geometry only");
        assert_eq!(owner, Self::window_thread_process_id(hwnd));
        assert!(consent());
        if hwnd == APP.hwnd { return Self::launcher_position(hwnd, owner, rect, consent); }
        assert_eq!(hwnd, PEER.hwnd);
        if owner == (52,62) { effect("replacement-write"); }
        PEER_RECT.set(rect.0 as i32);
        if rect.0 == 100 {
            effect("peer-rollback");
        } else {
            effect("peer-layout");
            if BOUNCE.get() { PHYSICAL.set(1); }
            if PEER_SWAP.get() == 3 { PEER_OWNER.set((52,62)); PEER_RECT.set(144); }
        }
        Ok(())
    }
    fn foreground_window() -> Result<isize> { NATIVE_FOREGROUND.get().ok_or("no foreground") }
    fn launcher_position(_: isize, owner: Owner, rect: &Rect, consent: &dyn Fn() -> bool) -> Result<()> {
        assert_eq!(NATIVE_OWNER.get(), owner);
        assert!(consent());
        effect("launcher-write");
        if REPLACE.get() { NATIVE_OWNER.set((42,26)); return Err("replacement"); }
        if REFUSE.get() { return Err("injected write refusal"); }
        PHYSICAL.set(if BOUNCE_BEFORE_READBACK.get() { 1 } else { rect.0 });
        if PEER_SWAP.get() == 2 { PEER_OWNER.set((52,62)); PEER_RECT.set(144); }
        if TAKE_FOREGROUND.get() { NATIVE_FOREGROUND.set(Some(PEER.hwnd)); }
        Ok(())
    }
}
mod desktop_reveal {
    pub fn native_foreground_fresh(id: u64, hwnd: isize, owner: super::Owner) -> bool {
        super::FRESH_ACTIVATION.get() && id == 7 && hwnd == super::APP.hwnd && owner == (41,25)
    }
}
mod dwindle_tree { pub fn discard_insertion(_: &[String], _: &str) {} }
fn unique_monitor_index(indices: impl Iterator<Item = isize>, actual: isize) -> Option<usize> {
    indices.enumerate().find_map(|(idx,id)| (id == actual).then_some(idx))
}
thread_local! { static EFFECTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) }; }
fn effect(s: &'static str) { EFFECTS.with(|e| e.borrow_mut().push(s)); }
fn effects() -> Vec<&'static str> { EFFECTS.with(|e| std::mem::take(&mut *e.borrow_mut())) }
#[derive(Clone, Copy, PartialEq, Debug)]
struct Window { hwnd: isize, legacy_float: bool }
impl Window {
    fn center(&mut self, _: &(), _: bool) -> Result<()> { effect("center"); Ok(()) }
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
enum Placement { None, Center }
impl Placement {
    fn should_center(self) -> bool { matches!(self, Self::Center) }
    fn should_resize(self) -> bool { self.should_center() }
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
impl Container {
    fn windows(&self) -> &VecDeque<Window> { &self.windows }
    fn windows_mut(&mut self) -> &mut VecDeque<Window> { &mut self.windows }
    fn add_window(&mut self, w: Window) { self.windows.push_back(w); }
    fn focus_window(&mut self, _: usize) {}
}
#[derive(Clone, Default)]
struct Globals { work_area: () }
#[derive(Clone, Default)]
struct Workspace {
    tile: bool, globals: Globals, layer: WorkspaceLayer, floats: VecDeque<Window>, containers: Vec<Container>, failed: bool,
    resize_dimensions: Vec<()>, latest_layout: Vec<()>, layout: (), layout_base: (), layout_options: (),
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
    fn new_container_for_window(&mut self, w: Window) { self.containers.push(Container {windows:[w].into(), id:w.hwnd.to_string()}); }
    fn container_idx_for_window(&self, hwnd: isize) -> Option<usize> { self.containers.iter().position(|c| c.windows.iter().any(|w| w.hwnd == hwnd)) }
    fn container_for_window(&self, hwnd: isize) -> Option<&Container> { self.container_idx_for_window(hwnd).map(|i| &self.containers[i]) }
    fn project_tiles(&self) -> Vec<Option<Rect>> { self.containers.iter().map(|_| Some(Rect(self.display))).collect() }
    /* GEOMETRY */
    #[cfg(scoped_peer_turn)]
    fn update_inner(&mut self, animate: bool, _: Option<()>, _: bool, plan: Option<LauncherTile<'_>>) -> Result<bool> {
        assert!(!animate);
        let plan = plan.unwrap();
        let slots = plan.first_plan.expect("launcher plan only; cannot issue native effects");
        slots.set(self.containers.iter().flat_map(|c| c.windows.iter()).map(|&w|
            (w, Rect(if w == APP { self.display } else { 50 }), false)).collect());
        if PEER_SWAP.get() == 1 { PEER_OWNER.set((52,62)); }
        Ok(true)
    }
    fn update_launcher_tiles(&mut self, hwnd: isize, owner: Owner, consent: &dyn Fn() -> bool, rect: Option<Rect>) -> Result<()> {
        assert_eq!(owner, (41, 25));
        assert!(self.containers.iter().any(|c| c.windows.iter().any(|w| w.hwnd == hwnd)));
        assert!(consent());
        if let Some(rect) = rect {
            assert_eq!(rect.0, self.display);
            effect("peer-layout");
            if self.containers.len() > 1 { PEER_RECT.set(50); }
            if BOUNCE.get() { PHYSICAL.set(1); }
        } else {
            effect("launcher-write");
        }
        if self.failed { Err("injected write refusal") } else { Ok(()) }
    }
}
struct Monitor { spaces: [Workspace; 1], id: isize }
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
mod quit { pub fn requested() -> bool { false } }
mod stackbar_manager { pub fn send_notification() { super::effect("stackbar"); } }
struct WindowManager {
    m: [Monitor; 2], chooser_grant: bool, work_area_offset: (), mouse_follows_focus: bool,
    selected: usize, foreground: Option<isize>, physical: usize, profile_float: bool,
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
            float_override_placement: Placement::Center, floating_layer_placement: Placement::Center, float_rule_placement: Placement::Center,
        }
    }
}
fn manager(chooser_grant: bool) -> WindowManager {
    WindowManager {
        m: std::array::from_fn(|i| Monitor {spaces:[Workspace {tile:true, display:i as isize + 1, ..Default::default()}], id:i as isize + 1}),
        chooser_grant, work_area_offset: (), mouse_follows_focus: false,
        selected: 0, foreground: None, physical: 0, profile_float: false,
        bounce: false, early_bounce: false, append: false, replace: false, take_foreground: false, receipt_fresh: true,
        source_append: false, bounce_on_hide: false, open_here: false, uncloack_to_ignore: 0,
    }
}
fn expected(base: &[&'static str], repair_only: &[&'static str]) -> Vec<&'static str> {
    base.iter().chain(if cfg!(repaired) && !cfg!(scoped_peer_turn) {repair_only} else {&[]}).copied().collect()
}
const APP: Window = Window { hwnd: 9, legacy_float: false };
const PEER: Window = Window { hwnd: 8, legacy_float: false };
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
    assert_eq!(wm.m[0].spaces[0].floats.front(), Some(&app));
    assert_eq!(effects(), ["chooser-claim", "center", "ordinary-update", "focus"]);
    Ok(())
}
#[test]
fn matched_center_also_wins_if_manage_arrives_before_show() -> Result<()> {
    let mut wm = manager(true);
    let app = Window { legacy_float: true, ..APP };
    wm.admit(app, WindowManagerEvent::Manage(app), false, false)?;
    assert_eq!(wm.m[0].spaces[0].floats.front(), Some(&app));
    assert_eq!(effects(), ["chooser-claim", "center", "ordinary-update", "focus"]);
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
    wm.m[0].spaces[0].new_container_for_window(PEER);
    wm.m[1].spaces[0].failed = true;
    wm.admit(APP, show(APP), true, false)?;
    assert!(wm.m[1].spaces[0].containers.is_empty(), "refused write published a ghost destination tile");
    assert_eq!(wm.m[0].spaces[0].containers.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), [PEER, APP]);
    assert_eq!(effects(), ["launcher-globals", "launcher-write", "launcher-unconfirmed", "launcher-globals", "ordinary-update"]);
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
            vec!["launcher-unconfirmed", "launcher-globals", "ordinary-update"]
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
    assert_eq!(seen.iter().filter(|&&e| e == "ordinary-update").count(), 1);
    assert!(seen.contains(&"launcher-unconfirmed"));
    assert!(!seen.contains(&"focus") && !seen.contains(&"model-focus"));
    assert_eq!(seen, ["launcher-globals", "launcher-write", "peer-layout", "peer-rollback",
                      "launcher-unconfirmed", "launcher-globals", "ordinary-update"]);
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
    assert_eq!(effects(), ["launcher-globals", "launcher-write", "launcher-unconfirmed", "launcher-globals", "ordinary-update"]);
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

'''
assert fixture.count('/* FIRST_ADMISSION */') == 1
with tempfile.TemporaryDirectory(prefix='aether-first-admission-') as td:
    path = Path(td)
    outcome = 'Claim' if 'enum Claim' in chooser_logic else 'bool'
    claim = """pub(crate) fn claim(wm: &WindowManager, e: WindowManagerEvent, o: WindowManagerEvent, m: usize, s: usize, permits: bool) -> Option<OUTCOME> {
        effect("chooser-claim"); claim_inner(wm,e,o,m,s,permits)
    }""".replace('OUTCOME', outcome)
    generated = (fixture.replace('/* FIRST_ADMISSION */', body).replace('/* CLAIM_RETURN */', claim)
                 .replace('/* GEOMETRY */', geometry).replace('/* FOREGROUND */', foreground)
                 .replace('/* API_BODY */', api_body)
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
    subprocess.run(['rustc', '--edition=2024', '--test', '-Awarnings', *(['--cfg', 'repaired'] if repair else []), *(['--cfg', 'scoped_peer_turn'] if plan else []), str(path/'fixture.rs'), '-o', str(exe)], check=True)
    # The facade reuses the same HWNDs; the extracted native lanes are global.
    subprocess.run([str(exe), "--test-threads=1", *os.environ.get("AETHER_TEST_FILTER", "").split()], check=True)
