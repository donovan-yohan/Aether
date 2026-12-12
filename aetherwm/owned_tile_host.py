# Run the production hide/restore path with a shared shell view and per-HWND parks.
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import sys

base = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True
spec = spec_from_file_location('cloak_host', base / 'tests/modifier-drag/cloak-host.py')
if spec is None or spec.loader is None:
    raise RuntimeError('missing modifier-drag cloak fixture')
fixture = module_from_spec(spec)
spec.loader.exec_module(fixture)
between = fixture.between
source = fixture.HARNESS
window = (fixture.SRC / 'window.rs').read_text()
manager = (fixture.SRC / 'window_manager.rs').read_text()
reindex = between(manager, '    pub fn update_known_hwnds(', '    /// Called by the Hyprland startup path')
reindex = reindex.replace(between(reindex, '            // Update reaper cache', '            // Store new hwnds'), '')
reindex = reindex.replace('tracing::trace!("updating list of known hwnds");', '')

# Only the two application windows share a shell cloak. Their HWND geometry
# and park inverses remain independent. The original fixture keeps all its tests.
source = source.replace('super::record(hwnd.0, flags);', r'''
        super::record(hwnd.0, flags);
        if matches!(hwnd.0, LG | PEN) { SHARED.store(flags, Ordering::SeqCst); }
''').replace('mod com {', 'mod com { use super::*;')
# Keep the actual park ledger, native reservations, and placement FIFO. Replace
# only the journal, platform calls, and the locks supplied by parking_lot.
park = (fixture.SRC / 'park.rs').read_text()
api = (fixture.SRC / 'windows_api.rs').read_text()
source = source.replace(between(source, 'mod park {', 'mod border_manager {'), r'''
#[allow(dead_code)]
mod park {
    use super::*;
    use super::Lock as Mutex;
    use std::result::Result;
    #[derive(Default)]
    struct RECT { left: i32, top: i32 }
    #[allow(non_snake_case)]
    unsafe fn GetWindowRect(hwnd: HWND, rect: &mut RECT) -> crate::Result<()> {
        (rect.left, rect.top) = position(hwnd.0);
        Ok(())
    }
    static PARKED: LazyLock<Mutex<HashMap<isize, ParkState>>> = LazyLock::new(|| Lock::new(HashMap::new()));
    fn save(_: &HashMap<isize, ParkState>) {}
''' + between(park, 'const PARK_X:', 'lazy_static! {') + between(
    park, 'pub fn is_parked(', '/// Reassert an existing park') + between(
    park, 'pub(crate) fn reserve_unpark_for_owner(', '/// A stack callback') + between(
    park, 'pub(crate) fn is_physically_parked(', '/// Where a parked window') + r'''
}
static POSITIONS: LazyLock<Mutex<HashMap<isize, (i32, i32)>>> = LazyLock::new(Mutex::default);
const HOME: (i32, i32) = (237, 95);
fn position(hwnd: isize) -> (i32, i32) {
    *POSITIONS.lock().unwrap().get(&hwnd).unwrap_or(&HOME)
}
macro_rules! fixture_error { ($($arg:tt)*) => {{ let _ = format_args!($($arg)*); }}; }
pub(crate) use fixture_error;
impl WindowsApi {
    fn move_outer_origin_now(hwnd: isize, x: i32, y: i32, _: bool) -> Result<()> {
        assert!(matches!(hwnd, LG | PEN));
        assert!(HIDDEN_HWNDS.is_unlocked());
        POSITIONS.lock().unwrap().insert(hwnd, (x, y));
        Ok(())
    }
''' + between(api, '    pub(crate) fn reserve_park_placement(', '    pub(crate) fn defer_modifier_repair(') + r'''
}
''')
source = source.replace('struct Lock<T>', '#[derive(Default)]\nstruct Lock<T>')
source = source.replace('extern crate self as eyre;', 'mod eyre { pub(crate) use crate::{Result, fixture_error as eyre}; }')
source = source.replace(between(source, 'fn native_placement<T,', 'PLACEMENT_SUBMISSION'), '''
fn native_placement<T>(hwnd: isize, owner: (u32, u32), write: impl FnOnce() -> Result<T> + Send + 'static)
    -> impl FnOnce() -> Result<T> + Send + 'static {
    move || {
        if owner.0 == 0 || WindowsApi::window_thread_process_id(hwnd) != owner { return Err(()); }
        write()
    }
}
''')
source = source.replace('fn is_cloaked(&self) -> Result<bool> { Ok(false) }', '''
    fn is_cloaked(&self) -> Result<bool> {
        Ok(matches!(self.hwnd, LG | PEN) && SHARED.load(Ordering::SeqCst) == 2)
    }''')
source += r'''
const LG: isize = 0xf0f0e;
const PEN: isize = 0x210fca;
static SHARED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
fn presented(hwnd: isize) -> bool {
    !Window::from(hwnd).is_cloaked().unwrap() && !park::is_parked(hwnd) && position(hwnd) == HOME
}

#[test]
fn owned_tile_preserves_park_when_shell_state_changes_while_away() {
    index(&[(LG, 0), (PEN, 1)]);
    let target = Window::from(LG);
    target.hide();
    assert!(park::is_parked(LG));
    let before = writes(LG);
    SHARED.store(2, Ordering::SeqCst);
    target.hide();
    assert_eq!(writes(LG), before, "a re-hide must not stack a cloak on a park");
    SHARED.store(0, Ordering::SeqCst);
    target.restore();
    assert!(presented(LG));
    index(&[]);
}
#[test]
fn owned_tile_does_not_overtake_pending_cloak() {
    let target = Window::from(LG);
    index(&[(LG, 0)]);
    let before = writes(LG);
    let held = while_busy(LG, || {
        target.hide();
        index(&[(LG, 0), (PEN, 1)]);
        target.hide();
        assert!(!park::is_parked(LG), "a previous cloak already owns this hide");
    });
    assert_eq!(held, before);
    target.restore();
    assert!(presented(LG));
    index(&[]);
}
#[test]
fn owned_tile_does_not_convert_an_existing_cloak() {
    index(&[(LG, 0)]);
    let target = Window::from(LG);
    target.hide();
    index(&[(LG, 0), (PEN, 1)]);
    target.hide();
    assert!(!park::is_parked(LG));
    target.restore();
    assert!(presented(LG) && presented(PEN));
    index(&[]);
}
#[test]
fn owned_tile_survives_other_monitor_switch() {
    index(&[(LG, 0), (PEN, 1)]);
    for (outgoing, other) in [(LG, PEN), (PEN, LG)] {
        Window::from(outgoing).hide();
        assert!(!presented(outgoing));
        assert!(presented(other), "shell cloak hid the tile on the still-selected display");
        assert!(HIDDEN_HWNDS.lock().contains(&outgoing));
        assert!(!HIDDEN_HWNDS.lock().contains(&other));
        Window::from(outgoing).restore();
        assert!(presented(outgoing) && presented(other));
        assert!(!HIDDEN_HWNDS.lock().contains(&outgoing));
    }
    index(&[]);
}
'''
source = source.replace('pub const SW_HIDE:', r'''
    pub const GW_OWNER: u32 = 4;
    pub unsafe fn GetWindow(hwnd: crate::HWND, kind: u32) -> crate::Result<crate::HWND> {
        assert_eq!(kind, GW_OWNER);
        crate::LOOKUPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if hwnd.0 == crate::PEN { Ok(crate::HWND(crate::LG)) } else { Err(()) }
    }
    pub const SW_HIDE:''')
source = source.replace('fn window_thread_process_id(_: isize) -> (u32, u32) { (1, 1) }', '''
    fn window_thread_process_id(hwnd: isize) -> (u32, u32) {
        if hwnd == PEN { (1, THREAD.load(Ordering::SeqCst)) } else { (1, 1) }
    }''')
source += r'''
static LOOKUPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static STYLE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x40100);
static THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
struct ExtendedWindowStyle(u32);
impl ExtendedWindowStyle {
    const APPWINDOW: Self = Self(0x40000);
    fn contains(&self, mask: Self) -> bool { self.0 & mask.0 == mask.0 }
}
mod monitor {
    use super::*;
    #[derive(Default)]
    pub struct Monitor(pub Vec<Space>);
    #[derive(Default)]
    pub struct Space { pub floats: Vec<Window>, pub tiles: Vec<Tile>, pub monocle_container: Option<Tile>, pub maximized_window: Option<Window> }
    pub struct Tile(pub Window);
    impl Monitor { pub fn workspaces(&self) -> &[Space] { &self.0 } }
    impl Space {
        pub fn containers(&self) -> &[Tile] { &self.tiles }
        pub fn floating_windows(&self) -> &[Window] { &self.floats }
        pub fn contains_window(&self, hwnd: isize) -> bool {
            self.tiles.iter().chain(&self.monocle_container).any(|t| t.0.hwnd == hwnd)
                || self.floats.iter().any(|w| w.hwnd == hwnd)
                || self.maximized_window.is_some_and(|w| w.hwnd == hwnd)
        }
    }
    impl Tile { pub fn windows(&self) -> &[Window] { std::slice::from_ref(&self.0) } }
}
impl Window {
    fn ex_style(self) -> Result<ExtendedWindowStyle> { Ok(ExtendedWindowStyle(STYLE.load(Ordering::SeqCst))) }
''' + between(window, '    pub(crate) fn index_owned_tiles(', '    pub fn is_maximized(') + r'''
}
fn index(routes: &[(isize, usize)]) {
    use monitor::{Space, Tile};
    let mut displays = std::collections::VecDeque::from([monitor::Monitor::default(), monitor::Monitor::default()]);
    for &(hwnd, display) in routes {
        displays[display].0.push(Space { tiles: vec![Tile(Window::from(hwnd))], ..Default::default() });
    }
    Window::index_owned_tiles(&displays);
}
#[derive(Default)]
struct Model {
    displays: std::collections::VecDeque<monitor::Monitor>,
    known_hwnds: HashMap<isize, (usize, usize)>,
    desktop_presentation_owners: Option<HashMap<isize, (u32, u32)>>,
}
impl Model {
    fn monitors(&self) -> &std::collections::VecDeque<monitor::Monitor> { &self.displays }
''' + reindex + between(manager, '    fn windows_for_restoration(', '    #[tracing::instrument(skip(self))]') + r'''
}

#[test]
fn owned_tile_same_slot_float_to_tile_refreshes_only_on_membership_change() {
    use monitor::{Monitor, Space, Tile};
    let child = Window::from(PEN);
    let mut wm = Model::default();
    wm.displays.push_back(Monitor(vec![Space { tiles: vec![Tile(Window::from(LG))], ..Default::default() }]));
    wm.displays.push_back(Monitor(vec![Space { floats: vec![child], ..Default::default() }]));
    wm.update_known_hwnds();
    let routes = wm.known_hwnds.clone();
    child.hide();
    assert!(child.is_cloaked().unwrap());
    child.restore();
    let space = &mut wm.displays[1].0[0];
    space.tiles.push(Tile(space.floats.pop().unwrap()));
    wm.update_known_hwnds();
    assert_eq!(wm.known_hwnds, routes);
    let lookups = LOOKUPS.load(Ordering::SeqCst);
    for _ in 0..10 { wm.update_known_hwnds(); }
    assert_eq!(LOOKUPS.load(Ordering::SeqCst), lookups, "unchanged events rescanned native owners");
    child.hide();
    let peer_visible = presented(LG);
    child.restore();
    assert!(peer_visible, "float became a tile without a route change; shell cloak hid its peer");
    let space = &mut wm.displays[1].0[0];
    space.maximized_window = Some(space.tiles.pop().unwrap().0);
    wm.update_known_hwnds();
    assert_eq!(wm.known_hwnds, routes);
    child.hide();
    assert!(child.is_cloaked().unwrap() && !park::is_parked(PEN));
    child.restore();
    index(&[]);
}
#[test]
fn owned_tile_pending_unpark_rehide_then_restore_never_stacks_a_cloak() {
    let target = Window::from(PEN);
    index(&[(LG, 0), (PEN, 1)]);
    target.hide();
    assert_eq!(position(PEN), (-24000, -24000));
    index(&[(PEN, 1)]);
    let before = writes(PEN);
    let held = while_busy(PEN, || {
        target.restore();
        assert!(!park::is_parked(PEN));
        target.hide();
        target.restore();
        assert_eq!(position(PEN), (-24000, -24000));
    });
    let after = writes(PEN);
    let visible = presented(PEN);
    if !visible { target.restore(); }
    assert_eq!(held, before);
    assert_eq!(position(PEN), HOME);
    assert!(visible, "park restored the geometry but the shared shell view stayed cloaked: {after:?}");
    assert_eq!(after, before);
    assert!(!HIDDEN_HWNDS.lock().contains(&PEN));
    target.hide();
    assert!(target.is_cloaked().unwrap() && !park::is_parked(PEN));
    target.restore();
    index(&[]);
}
#[test]
fn owned_tile_pending_inverse_survives_reindex_and_layer_change() {
    use monitor::{Monitor, Space};
    let target = Window::from(PEN);
    index(&[(LG, 0), (PEN, 1)]);
    target.hide();
    let mut model = Model::default();
    model.displays.push_back(Monitor(vec![Space { floats: vec![target], ..Default::default() }]));
    let mut tracked = false;
    let mut parked_again = false;
    while_busy(PEN, || {
        target.restore();
        model.update_known_hwnds();
        tracked = model.windows_for_restoration().iter().any(|(w, skip)| w.hwnd == PEN && !skip);
        target.hide();
        parked_again = park::is_parked(PEN);
    });
    target.restore();
    assert!(presented(PEN));
    assert!(tracked && parked_again, "pending inverse was lost on reindex: tracked={tracked}, parked_again={parked_again}");
    assert!(model.windows_for_restoration().is_empty());
    index(&[]);
}
#[test]
fn owned_tile_reused_handle_cannot_inherit_an_earlier_origin() {
    let target = Window::from(PEN);
    index(&[(LG, 0), (PEN, 1)]);
    target.hide();
    index(&[(PEN, 1)]);
    THREAD.store(2, Ordering::SeqCst);
    let replacement = (430, 200);
    POSITIONS.lock().unwrap().insert(PEN, replacement);
    let before = writes(PEN);
    target.restore();
    let moved = position(PEN);
    let after = writes(PEN);
    THREAD.store(1, Ordering::SeqCst);
    if park::is_parked(PEN) { target.restore(); }
    index(&[]);
    assert_eq!(moved, replacement, "applied the previous owner's park origin to a recycled HWND");
    assert_eq!(after, before, "fell back to Explorer on a conflicting park");
}
#[test]
fn owned_tile_replacement_gets_its_own_cloak_inverse() {
    let target = Window::from(PEN);
    index(&[(LG, 0), (PEN, 1)]);
    target.hide();
    index(&[(PEN, 1)]);
    let replacement = (430, 200);
    THREAD.store(2, Ordering::SeqCst);
    POSITIONS.lock().unwrap().insert(PEN, replacement);
    target.hide();
    let hidden = target.is_cloaked().unwrap();
    target.restore();
    let visible = !target.is_cloaked().unwrap();
    let after = position(PEN);
    THREAD.store(1, Ordering::SeqCst);
    POSITIONS.lock().unwrap().insert(PEN, HOME);
    if park::is_parked(PEN) { target.restore(); }
    if !visible { target.restore(); }
    index(&[]);
    assert!(hidden && visible, "old park swallowed a fresh owner's cloak inverse");
    assert_eq!(after, replacement);
}
#[test]
fn owned_tile_loses_peer_after_direct_monitor_removal() {
    use monitor::{Monitor, Space, Tile};
    let mut wm = Model::default();
    for hwnd in [LG, PEN] {
        wm.displays.push_back(Monitor(vec![Space { tiles: vec![Tile(Window::from(hwnd))], ..Default::default() }]));
    }
    wm.update_known_hwnds();
    // monitor_reconciliator removes disconnected HWNDs directly from known_hwnds.
    wm.displays.pop_back();
    wm.known_hwnds.remove(&PEN);
    wm.update_known_hwnds();
    let target = Window::from(LG);
    target.hide();
    let ordinary = target.is_cloaked().unwrap() && !park::is_parked(LG);
    target.restore();
    index(&[]);
    assert!(ordinary, "removed display still authorized a new tile park");
}
#[test]
fn owned_tile_park_is_not_stranded_by_monocle_at_shutdown() {
    use monitor::{Space, Tile};
    let target = Window::from(LG);
    index(&[(LG, 0), (PEN, 1)]);
    target.hide();
    let mut model = Model::default();
    model.displays.push_back(monitor::Monitor(vec![Space {
        monocle_container: Some(Tile(target)), ..Default::default()
    }]));
    for (window, monocle) in model.windows_for_restoration() {
        if !monocle || window.has_desktop_visibility() { window.restore(); }
    }
    assert!(presented(LG), "ordinary shutdown skipped a parked monocle");
    index(&[]);
}
#[test]
fn owned_tile_rehide_after_peer_exit_preserves_one_inverse() {
    index(&[(LG, 0), (PEN, 1)]);
    let target = Window::from(PEN);
    target.hide();
    assert!(park::is_parked(PEN));
    index(&[(PEN, 1)]);
    target.hide();
    target.restore();
    assert!(presented(PEN));
    target.hide();
    assert!(target.is_cloaked().unwrap() && !park::is_parked(PEN));
    target.restore();
    index(&[]);
}
#[test]
fn owned_tile_rechecks_identity_and_requires_appwindow() {
    for (style, thread) in [(0x100, 1), (0x40100, 2)] {
        STYLE.store(style, Ordering::SeqCst);
        THREAD.store(1, Ordering::SeqCst);
        index(&[(LG, 0), (PEN, 1)]);
        THREAD.store(thread, Ordering::SeqCst);
        let target = Window::from(PEN);
        target.hide();
        assert!(target.is_cloaked().unwrap() && !park::is_parked(PEN));
        target.restore();
        assert!(presented(PEN));
    }
    THREAD.store(1, Ordering::SeqCst);
    index(&[]);
}
#[test]
fn owned_tile_requires_two_managed_displays_and_matching_thread() {
    for (routes, thread) in [(vec![(PEN, 1)], 1), (vec![(LG, 0), (PEN, 0)], 1), (vec![(LG, 0), (PEN, 1)], 2)] {
        THREAD.store(thread, Ordering::SeqCst);
        index(&routes);
        let target = Window::from(PEN);
        target.hide();
        assert!(target.is_cloaked().unwrap() && !park::is_parked(PEN));
        target.restore();
        assert!(presented(PEN));
    }
    THREAD.store(1, Ordering::SeqCst);
    index(&[]);
}
'''

# Once the visibility ticket retires, the strip and regular overlay must agree
# even though the shell never cloaked the independently parked window.
animation = (fixture.SRC / 'animation/workspace.rs').read_text()
source += r'''
mod window { pub(super) use super::Window; }
impl WindowsApi {
    fn is_window_cloaked(hwnd: isize) -> Result<bool> { Window::from(hwnd).is_cloaked() }
}
fn scroll_pending(_: isize, _: bool) -> bool { false }
''' + between(animation, 'fn overlay_hidden(', '/// Called by a workspace instead') + r'''
fn strip_accepts(hwnd: isize, hidden: bool) -> bool {
''' + between(animation, '        // An inactive workspace can also be laid out.', '        managed.push(hwnd);') + r'''
    true
}
fn ordinary_overlay_shows(hwnd: isize) -> bool {
''' + between(animation, '    let shown = |hwnd: isize|', '    let wa = workspace.globals.work_area;') + r'''
    shown(hwnd)
}
#[test]
fn owned_tile_settled_park_allows_reversal_but_is_not_a_visible_overlay_member() {
    index(&[(LG, 0), (PEN, 1)]);
    let target = Window::from(PEN);
    while_busy(PEN, || {
        target.hide();
        assert!(target.has_tile_park() && !target.is_cloaked().unwrap());
        assert_eq!(position(PEN), HOME);
        assert!(!strip_accepts(PEN, true), "a park intent is not offscreen evidence");
    });
    assert!(park::is_physically_parked(PEN));
    assert!(strip_accepts(PEN, true) && !strip_accepts(PEN, false));
    assert!(!ordinary_overlay_shows(PEN) && ordinary_overlay_shows(LG));
    THREAD.store(2, Ordering::SeqCst);
    assert!(!strip_accepts(PEN, true), "a reused handle must not inherit the park");
    THREAD.store(1, Ordering::SeqCst);
    target.restore();
    assert_eq!(position(PEN), HOME);
    assert!(strip_accepts(PEN, false) && ordinary_overlay_shows(PEN));
    index(&[]);
}
'''
vars(fixture)['HARNESS'] = source
if __name__ == "__main__":
    raise SystemExit(fixture.main())