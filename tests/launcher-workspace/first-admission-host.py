#!/usr/bin/env python3
"""Run the real first-membership/layout branch with recording Win32 boundaries."""
import os
from pathlib import Path
import subprocess
import tempfile

root = Path(__file__).resolve().parents[2]
source = Path(os.environ.get('AETHER_FIRST_ADMISSION_SOURCE', root / 'aetherwm/komorebi/src/process_event.rs')).read_text()
start = source.index('                            let legacy_float = ')
end = source.index('\n                        }\n\n                        if workspace_contains_window {', start)
body = source[start:end]
assert body.count('open_floating::claim(') == 1

fixture = r'''
extern crate self as tracing;
#[macro_export]
macro_rules! warn { ($($anything:tt)*) => {} }
use std::{cell::RefCell, collections::VecDeque};
type Result<T> = std::result::Result<T, &'static str>;
type Owner = (u32, u32);
thread_local! { static EFFECTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) }; }
fn effect(s: &'static str) { EFFECTS.with(|e| e.borrow_mut().push(s)); }
fn effects() -> Vec<&'static str> { EFFECTS.with(|e| std::mem::take(&mut *e.borrow_mut())) }
#[derive(Clone, Copy, PartialEq, Debug)]
struct Window { hwnd: isize, legacy_float: bool }
impl Window {
    fn center(&mut self, _: &(), _: bool) -> Result<()> { effect("center"); Ok(()) }
    fn focus(self, _: bool) -> Result<()> { effect("focus"); Ok(()) }
}
#[derive(Clone, Copy)]
enum WindowManagerEvent { Show, Manage(Window) }
#[derive(Clone, Copy)]
enum Placement { None, Center }
impl Placement {
    fn should_center(self) -> bool { matches!(self, Self::Center) }
    fn should_resize(self) -> bool { self.should_center() }
}
enum WindowContainerBehaviour { Create, Append }
struct Behaviour {
    float_override: bool, floating_layer_override: bool, current_behaviour: WindowContainerBehaviour,
    float_override_placement: Placement, floating_layer_placement: Placement, float_rule_placement: Placement,
}
#[derive(Default)]
enum WorkspaceLayer { Floating, #[default] Tiling }
#[derive(Default)]
struct Container(Vec<Window>);
impl Container { fn add_window(&mut self, w: Window) { self.0.push(w); } }
#[derive(Default)]
struct Globals { work_area: () }
#[derive(Default)]
struct Workspace {
    tile: bool, globals: Globals, layer: WorkspaceLayer, floats: VecDeque<Window>, tiles: Vec<Container>, failed: bool,
}
trait OptionExt<T> { fn ok_or_eyre(self, msg: &'static str) -> Result<T>; }
impl<T> OptionExt<T> for Option<T> {
    fn ok_or_eyre(self, msg: &'static str) -> Result<T> { self.ok_or(msg) }
}
impl Workspace {
    fn floating_windows_mut(&mut self) -> &mut VecDeque<Window> { &mut self.floats }
    fn floating_windows(&self) -> &VecDeque<Window> { &self.floats }
    fn containers(&self) -> &[Container] { &self.tiles }
    fn focused_container_mut(&mut self) -> Option<&mut Container> { self.tiles.last_mut() }
    fn new_container_for_window(&mut self, w: Window) { self.tiles.push(Container(vec![w])); }
    fn update_launcher_tiles(&mut self, hwnd: isize, owner: Owner, consent: &dyn Fn() -> bool, _: Option<()>) -> Result<()> {
        assert_eq!(owner, (41, 25));
        assert!(self.tiles.iter().any(|c| c.0.iter().any(|w| w.hwnd == hwnd)));
        assert!(consent());
        effect("launcher-write");
        if self.failed { Err("injected write refusal") } else { Ok(()) }
    }
}
struct Monitor([Workspace; 1]);
impl Monitor {
    fn update_workspace_globals(&mut self, _: usize, _: ()) { effect("launcher-globals"); }
    fn workspaces_mut(&mut self) -> &mut [Workspace] { &mut self.0 }
}
mod hypr {
    pub mod rules { pub fn legacy_float_rule(w: super::super::Window) -> Option<bool> { Some(w.legacy_float) } }
    pub mod open_floating {
        use super::super::*;
        pub fn claim(wm: &WindowManager, _: WindowManagerEvent, _: WindowManagerEvent, m: usize, s: usize, permits: bool) -> bool {
            assert_eq!((m,s), (0,0));
            effect("chooser-claim");
            wm.chooser_grant && permits
        }
    }
    pub mod launch_workspace { pub fn existing_workspace_placement_failed(_: isize, _: super::super::Owner) { super::super::effect("launcher-unconfirmed"); } }
}
mod quit { pub fn requested() -> bool { false } }
mod stackbar_manager { pub fn send_notification() { super::effect("stackbar"); } }
struct WindowManager { m: [Monitor; 2], chooser_grant: bool, work_area_offset: (), mouse_follows_focus: bool }
impl WindowManager {
    fn monitors_mut(&mut self) -> &mut [Monitor] { &mut self.m }
    fn focused_workspace(&self) -> Result<&Workspace> { Ok(&self.m[0].0[0]) }
    fn update_focused_workspace(&mut self, _: bool, _: bool) -> Result<()> { effect("ordinary-update"); Ok(()) }
    fn update_focused_workspace_by_monitor_idx(&mut self, m: usize) -> Result<()> {
        assert_eq!(m, 1); effect("destination-update"); Ok(())
    }
    fn admit(&mut self, window: Window, chooser_event: WindowManagerEvent, open_here: bool, profile_float: bool) -> Result<()> {
        let event = chooser_event;
        let original_event = event;
        let existing_workspace_placement = open_here.then_some(((1, 0), (41, 25)));
        let focused_monitor_idx = usize::from(open_here);
        let focused_workspace_idx = 0;
        let workspace_tiles = true;
        let behaviour = Behaviour {
            float_override: profile_float, floating_layer_override: false, current_behaviour: WindowContainerBehaviour::Create,
            float_override_placement: Placement::Center, floating_layer_placement: Placement::Center, float_rule_placement: Placement::Center,
        };
        /* FIRST_ADMISSION */
        Ok(())
    }
}
fn manager(chooser_grant: bool) -> WindowManager {
    WindowManager {
        m: std::array::from_fn(|_| Monitor([Workspace {tile:true, ..Default::default()}])),
        chooser_grant, work_area_offset: (), mouse_follows_focus: false,
    }
}
const APP: Window = Window { hwnd: 9, legacy_float: false };
const PEER: Window = Window { hwnd: 8, legacy_float: false };
#[test]
fn chooser_app_preserves_both_its_rectangle_and_peer_tiles() -> Result<()> {
    let mut wm = manager(true);
    wm.m[0].0[0].new_container_for_window(PEER);
    wm.admit(APP, WindowManagerEvent::Show, false, false)?;
    assert_eq!(wm.m[0].0[0].floats.iter().copied().collect::<Vec<_>>(), [APP]);
    assert_eq!(wm.m[0].0[0].tiles[0].0, [PEER]);
    assert_eq!(effects(), ["chooser-claim"]);
    Ok(())
}
#[test]
fn chooser_does_not_refocus_an_empty_workspace_after_show_or_manage() -> Result<()> {
    for event in [WindowManagerEvent::Show, WindowManagerEvent::Manage(APP)] {
        let mut wm = manager(true);
        wm.admit(APP, event, false, false)?;
        assert_eq!(wm.m[0].0[0].floats.front(), Some(&APP));
        assert_eq!(effects(), ["chooser-claim"]);
    }
    Ok(())
}
#[test]
fn matching_legacy_center_beats_chooser_preservation() -> Result<()> {
    let mut wm = manager(true);
    let app = Window { legacy_float: true, ..APP };
    wm.admit(app, WindowManagerEvent::Show, false, false)?;
    assert_eq!(wm.m[0].0[0].floats.front(), Some(&app));
    assert_eq!(effects(), ["chooser-claim", "center", "ordinary-update", "focus"]);
    Ok(())
}
#[test]
fn ordinary_ungranted_show_still_tiles_and_focuses() -> Result<()> {
    let mut wm = manager(false);
    wm.admit(APP, WindowManagerEvent::Show, false, false)?;
    assert_eq!(wm.m[0].0[0].tiles[0].0, [APP]);
    assert_eq!(effects(), ["chooser-claim", "ordinary-update", "focus"]);
    Ok(())
}
#[test]
fn ordinary_launcher_uses_only_its_exact_target_and_tile_writer() -> Result<()> {
    for fail in [false, true] {
        let mut wm = manager(true); // A separate chooser is also waiting.
        wm.m[0].0[0].new_container_for_window(PEER);
        wm.m[1].0[0].failed = fail;
        wm.admit(APP, WindowManagerEvent::Show, true, false)?;
        assert_eq!(wm.m[0].0[0].tiles[0].0, [PEER]);
        assert_eq!(wm.m[1].0[0].tiles[0].0, [APP]);
        let mut expected = vec!["launcher-globals", "launcher-write"];
        if fail { expected.push("launcher-unconfirmed"); }
        assert_eq!(effects(), expected);
    }
    Ok(())
}
#[test]
fn profile_float_is_not_confirmed_by_the_ordinary_tile_grant() -> Result<()> {
    let mut wm = manager(false);
    wm.admit(APP, WindowManagerEvent::Show, true, true)?;
    assert_eq!(wm.m[1].0[0].floats.front(), Some(&APP));
    assert_eq!(effects(), ["launcher-globals", "launcher-unconfirmed", "destination-update"]);
    Ok(())
}
'''
assert fixture.count('/* FIRST_ADMISSION */') == 1
with tempfile.TemporaryDirectory(prefix='aether-first-admission-') as td:
    path = Path(td)
    (path/'fixture.rs').write_text(fixture.replace('/* FIRST_ADMISSION */', body))
    exe = path/('fixture.exe' if os.name == 'nt' else 'fixture')
    subprocess.run(['rustc', '--edition=2024', '--test', '-Awarnings', str(path/'fixture.rs'), '-o', str(exe)], check=True)
    subprocess.run([str(exe)], check=True)
