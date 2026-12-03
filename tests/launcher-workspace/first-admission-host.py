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
    fn window_thread_process_id(hwnd: isize) -> Owner { if hwnd == PEER.hwnd { (51,61) } else { NATIVE_OWNER.get() } }
    fn window_rect(hwnd: isize) -> Result<Rect> { assert_eq!(hwnd, PEER.hwnd); Ok(Rect(PEER_RECT.get() as isize)) }
    fn position_window_owned_now(hwnd: isize, rect: &Rect, top: bool, expected: Option<(Owner, &dyn Fn() -> bool)>) -> Result<()> {
        assert!(!top);
        let (owner, consent) = expected.expect("owned geometry only");
        assert_eq!(owner, Self::window_thread_process_id(hwnd));
        assert!(consent());
        if hwnd == APP.hwnd { return Self::launcher_position(hwnd, owner, rect, consent); }
        assert_eq!(hwnd, PEER.hwnd);
        PEER_RECT.set(rect.0 as i32);
        if rect.0 == 100 {
            effect("peer-rollback");
        } else {
            effect("peer-layout");
            if BOUNCE.get() { PHYSICAL.set(1); }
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
enum WindowManagerEvent { Show, Manage(Window), TopLevelObservation(WinEvent, Window, Owner, u64) }
#[derive(Clone, Copy)]
enum WinEvent { SystemForeground }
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
    pub mod rules { pub fn legacy_float_rule(w: super::super::Window) -> Option<bool> { Some(w.legacy_float) } }
    pub mod open_floating {
        use super::super::*;
        /* CLAIM_RETURN */
        pub fn claim_bool(wm: &WindowManager, _: WindowManagerEvent, _: WindowManagerEvent, m: usize, s: usize, permits: bool) -> bool {
            assert_eq!((m,s), (0,0));
            effect("chooser-claim");
            wm.chooser_grant && permits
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
    source_append: bool, bounce_on_hide: bool,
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
        self.profile_float = profile_float;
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
        let original_event = chooser_event;
        // The production launcher observation converts foreground-first to Show.
        let event = match chooser_event {
            WindowManagerEvent::TopLevelObservation(..) => WindowManagerEvent::Show,
            other => other,
        };
        let existing_workspace_placement = open_here.then_some(((1, 0), (41, 25)));
        let focused_monitor_idx = usize::from(open_here);
        let focused_workspace_idx = 0;
        let workspace_tiles = true;
        let behaviour = self.window_management_behaviour(focused_monitor_idx, focused_workspace_idx);
        /* FIRST_ADMISSION */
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
        source_append: false, bounce_on_hide: false,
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
    wm.admit(APP, WindowManagerEvent::Show, false, false)?;
    assert_eq!(wm.m[0].spaces[0].floats.iter().copied().collect::<Vec<_>>(), [APP]);
    assert_eq!(wm.m[0].spaces[0].containers[0].windows, [PEER]);
    assert_eq!(effects(), ["chooser-claim"]);
    Ok(())
}
#[test]
fn chooser_does_not_refocus_an_empty_workspace_after_show_or_manage() -> Result<()> {
    for event in [WindowManagerEvent::Show, WindowManagerEvent::Manage(APP)] {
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
    wm.admit(app, WindowManagerEvent::Show, false, false)?;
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
    wm.admit(APP, WindowManagerEvent::Show, false, false)?;
    assert_eq!(wm.m[0].spaces[0].containers[0].windows, [APP]);
    assert_eq!(effects(), ["chooser-claim", "ordinary-update", "focus"]);
    Ok(())
}
#[test]
fn ordinary_launcher_uses_only_its_exact_target_and_tile_writer() -> Result<()> {
    let mut wm = manager(true); // A separate chooser is also waiting.
    wm.m[0].spaces[0].new_container_for_window(PEER);
    wm.admit(APP, WindowManagerEvent::Show, true, false)?;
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
    wm.admit(APP, WindowManagerEvent::Show, true, false)?;
    assert!(wm.m[1].spaces[0].containers.is_empty(), "refused write published a ghost destination tile");
    assert_eq!(wm.m[0].spaces[0].containers.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), [PEER, APP]);
    assert_eq!(effects(), ["launcher-globals", "launcher-write", "launcher-unconfirmed", "launcher-globals", "ordinary-update"]);
    Ok(())
}
#[test]
fn profile_float_is_not_confirmed_by_the_ordinary_tile_grant() -> Result<()> {
    let mut wm = manager(false);
    wm.physical = 1;
    wm.admit(APP, WindowManagerEvent::Show, true, true)?;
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
    wm.admit(APP, WindowManagerEvent::Show, true, false)?;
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
        wm.admit(APP, WindowManagerEvent::Show, true, false)?;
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
    wm.admit(APP, WindowManagerEvent::Show, true, false)?;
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
    wm.admit(APP, WindowManagerEvent::Show, true, false)?;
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
'''
assert fixture.count('/* FIRST_ADMISSION */') == 1
with tempfile.TemporaryDirectory(prefix='aether-first-admission-') as td:
    path = Path(td)
    claim = ("pub fn claim(wm: &WindowManager, e: WindowManagerEvent, o: WindowManagerEvent, m: usize, s: usize, permits: bool) -> Option<bool> { let floats = claim_bool(wm,e,o,m,s,permits); wm.chooser_grant.then_some(floats) }" if repair else "pub use claim_bool as claim;")
    generated = (fixture.replace('/* FIRST_ADMISSION */', body).replace('/* CLAIM_RETURN */', claim)
                 .replace('/* GEOMETRY */', geometry).replace('/* FOREGROUND */', foreground)
                 .replace('/* API_BODY */', api_body)
                 .replace('/* PLAN */', '#[derive(Clone, Copy)]\n' + plan if plan else '')
                 .replace('/* LANE */', f'#[path = "{lanes}"] mod placement_lane;' if plan else ''))
    (path/'fixture.rs').write_text(generated)
    exe = path/('fixture.exe' if os.name == 'nt' else 'fixture')
    subprocess.run(['rustc', '--edition=2024', '--test', '-Awarnings', *(['--cfg', 'repaired'] if repair else []), *(['--cfg', 'scoped_peer_turn'] if plan else []), str(path/'fixture.rs'), '-o', str(exe)], check=True)
    # The facade reuses the same HWNDs; the extracted native lanes are global.
    subprocess.run([str(exe), "--test-threads=1"], check=True)
