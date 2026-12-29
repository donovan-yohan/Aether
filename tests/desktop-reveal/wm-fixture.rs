// The runner inserts the production command and focus methods. Only monitor
// enumeration, clocks, workspace visibility and unrelated native effects are facades.
mod eyre {
    pub type Result<T> = std::result::Result<T, &'static str>;
}
extern crate self as tracing;
macro_rules! info {
    ($($tt:tt)*) => {};
}
macro_rules! fixture_warn {
    ($($tt:tt)*) => {};
}
pub(crate) use fixture_warn as warn;
pub(crate) use info;
macro_rules! bail {
    ($message:literal) => {
        return Err($message)
    };
}
trait OptionExt<T> {
    fn ok_or_eyre(self, message: &'static str) -> eyre::Result<T>;
}
impl<T> OptionExt<T> for Option<T> {
    fn ok_or_eyre(self, message: &'static str) -> eyre::Result<T> {
        self.ok_or(message)
    }
}
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    sync::{LazyLock, Mutex, mpsc},
    time::Instant,
};
use desktop_settlement::{Turn, Visibility};
use window_manager_event::WindowManagerEvent;
mod quit {
    pub fn requested() -> bool { false }
}
mod window_manager_event {
    pub enum WindowManagerEvent { DesktopRevealSettled(std::num::NonZeroU64), Other }
}
mod winevent_listener {
    use super::*;
    pub fn event_tx() -> mpsc::Sender<WindowManagerEvent> { NATIVE_EVENTS.0.clone() }
}
static NATIVE_EVENTS: LazyLock<(mpsc::Sender<WindowManagerEvent>, Mutex<mpsc::Receiver<WindowManagerEvent>>)> =
    LazyLock::new(|| { let (send, recv) = mpsc::channel(); (send, Mutex::new(recv)) });
thread_local! {
    static EFFECTS: RefCell<Vec<(isize, bool)>> = const { RefCell::new(Vec::new()) };
    static FOREGROUND: Cell<isize> = const { Cell::new(0) };
    static HOLD_TURNS: Cell<bool> = const { Cell::new(false) };
    static TURNS: RefCell<Vec<(isize, bool, Turn)>> = const { RefCell::new(Vec::new()) };
}
type Rect = ();
struct Clock;
impl Clock {
    fn lock(&self) -> Box<Option<Instant>> {
        Box::new(None)
    }
}
static LAST_WORKSPACE_FOCUS: Clock = Clock;
#[derive(Clone, Default)]
struct Ring<T> {
    members: VecDeque<T>,
    selected: usize,
}
impl<T> Ring<T> {
    fn focus(&mut self, i: usize) {
        self.selected = i;
    }
    fn focused_idx(&self) -> usize {
        self.selected
    }
}
#[derive(Clone, Copy, Debug)]
struct Window {
    hwnd: isize,
}
impl From<isize> for Window {
    fn from(hwnd: isize) -> Self {
        Self { hwnd }
    }
}
impl Window {
    fn class(self) -> eyre::Result<String> {
        Ok("App".into())
    }
    fn can_hide_for_desktop(self, monitor: isize) -> bool {
        WindowsApi::monitor_from_window(self.hwnd) == monitor
    }
    fn hide_for_desktop(self, _: Option<std::num::NonZeroU64>, turn: Option<Turn>) {
        fixture_turn(self.hwnd, false, turn.unwrap());
    }
    fn restore_for_desktop(self, turn: Option<Turn>) {
        fixture_turn(self.hwnd, true, turn.unwrap());
    }
}
fn fixture_turn(hwnd: isize, show: bool, turn: Turn) {
    if HOLD_TURNS.get() {
        TURNS.with_borrow_mut(|turns| turns.push((hwnd, show, turn)));
    } else {
        fixture_finish(hwnd, show, turn, Visibility::Applied);
    }
}
fn fixture_finish(hwnd: isize, show: bool, turn: Turn, outcome: Visibility) {
    turn.enter();
    if outcome == Visibility::Applied {
        EFFECTS.with_borrow_mut(|writes| writes.push((hwnd, show)));
    }
    turn.finish(outcome);
}
struct WindowsApi;
impl WindowsApi {
    fn foreground_window() -> eyre::Result<isize> {
        Ok(FOREGROUND.get())
    }
    fn desktop_window() -> eyre::Result<isize> {
        Ok(-1)
    }
    fn monitor_from_window(hwnd: isize) -> isize {
        hwnd / 10
    }
    fn is_window_visible(hwnd: isize) -> bool {
        EFFECTS.with_borrow(|writes| {
            writes
                .iter()
                .rev()
                .find(|write| write.0 == hwnd)
                .is_none_or(|(_, visible)| *visible)
        })
    }
}
#[derive(Clone, Default)]
struct Workspace {
    name: Option<String>,
    scoped_layout: Option<&'static str>,
    launch_identity: modifier_drag_route::WorkspaceRouteIdentity,
    managed: Vec<Window>,
    drag_route_identity: modifier_drag_route::WorkspaceRouteIdentity,
}
impl Workspace {
    fn update(&mut self) -> eyre::Result<()> {
        Ok(())
    }
    fn contains_window(&self, hwnd: isize) -> bool {
        self.managed.iter().any(|window| window.hwnd == hwnd)
    }
    fn is_empty(&self) -> bool {
        self.managed.is_empty()
    }
    fn member_windows(&self) -> impl Iterator<Item = Window> + '_ {
        self.managed.iter().copied()
    }
}
#[derive(Default)]
struct Monitor {
    id: isize,
    scoped_layout: Option<&'static str>,
    workspaces: Ring<Workspace>,
    workspace_names: HashMap<usize, String>,
    last_focused_workspace: Option<usize>,
    work_area_offset: Option<Rect>,
    desktop_reveal: desktop_reveal::DesktopReveal,
}
impl Monitor {
    // The numbered-workspace host executes the actual layout constructor.
    // This marker proves that the preflight uses the correct monitor's room.
    fn fresh_workspace(&self) -> Workspace { Workspace { scoped_layout: self.scoped_layout, ..Default::default() } }
    fn workspaces(&self) -> &VecDeque<Workspace> {
        &self.workspaces.members
    }
    fn workspaces_mut(&mut self) -> &mut VecDeque<Workspace> {
        &mut self.workspaces.members
    }
    fn focused_workspace(&self) -> Option<&Workspace> {
        self.workspaces().get(self.focused_workspace_idx())
    }
    fn focused_workspace_idx(&self) -> usize {
        self.workspaces.selected
    }
    fn ensure_workspace_count(&mut self, count: usize) {
        if self.workspaces().len() < count {
            self.workspaces_mut().resize(count, Workspace::default());
        }
    }
    fn focused_workspace_mut(&mut self) -> Option<&mut Workspace> {
        let slot = self.focused_workspace_idx();
        self.workspaces_mut().get_mut(slot)
    }
    fn update_workspace_globals(&mut self, _: usize, _: Option<Rect>) {}
    /* MONITOR_FOCUS */
}
enum SocketMessage { ToggleDesktop }
struct WindowManager {
    monitors: Ring<Monitor>,
    is_paused: bool,
    desktop_presentation_owners: Option<()>,
}
impl WindowManager {
    /* PUBLIC_COMMAND */
    fn process_command_from(&mut self, message: SocketMessage, _: impl std::io::Write,
                            _: Option<isize>, desktop_input_revision: Option<u64>, _: Option<()>) -> eyre::Result<()> {
        match message {
            /* RAW_TOGGLE_ARM */
        }
        Ok(())
    }
    fn replay_desktop_press(&mut self, revision: u64) -> eyre::Result<()> {
        self.toggle_desktop(Some(revision)).map(|_| ())
    }
    fn process_event(&mut self, event: WindowManagerEvent) -> eyre::Result<()> {
        /* SETTLED_EVENT */
        panic!("unexpected fixture event")
    }
    fn focused_monitor_idx(&self) -> usize {
        self.monitors.selected
    }
    fn monitors(&self) -> &VecDeque<Monitor> {
        &self.monitors.members
    }
    fn monitors_mut(&mut self) -> &mut VecDeque<Monitor> {
        &mut self.monitors.members
    }
    fn focused_monitor(&self) -> Option<&Monitor> {
        self.monitors().get(self.focused_monitor_idx())
    }
    fn focused_monitor_mut(&mut self) -> Option<&mut Monitor> {
        self.monitors.members.get_mut(self.monitors.selected)
    }
    /* WM_POLICY */
}
mod hypr {
    fn numbered_workspaces() -> bool { false }
    macro_rules! slot_bail { ($($t:tt)*) => { return Err("workspace number out of range") }; }
    /* WORKSPACE_SLOT_CHECK */
    pub mod special {
        pub fn overlays_monitor(_: usize, _: isize) -> bool {
            false
        }
    }
    pub mod launch_workspace {
        mod composed {
            use super::super::super::Workspace;
            use std::sync::{Mutex, MutexGuard};

            struct Location { workspace: u64 }
            struct Lease { temporary: Location, origin: Location }
            struct Running { lease: Lease }
            struct Active(Mutex<Vec<Running>>);
            impl Active {
                fn lock(&self) -> MutexGuard<'_, Vec<Running>> { self.0.lock().unwrap() }
            }
            static ACTIVE: Active = Active(Mutex::new(Vec::new()));

            pub(crate) fn reserve(ws: &mut Workspace) {
                let workspace = ws.launch_identity.capture().unwrap().get();
                ACTIVE.lock().push(Running { lease: Lease {
                    temporary: Location { workspace }, origin: Location { workspace: 0 },
                } });
            }
            pub(crate) fn clear() { ACTIVE.lock().clear(); }
            /* LAUNCHER_RESERVATION */
        }
        pub(crate) use composed::*;

        pub fn navigation_changed() {}
    }
    pub mod rules {
        thread_local! {
            pub static CONFIGURED_TAIL: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
        }
        pub fn has_workspace_rule(id: i64) -> bool {
            opens_on_empty(id) || CONFIGURED_TAIL.with(|rule| rule.get() == Some(id))
        }
        pub fn opens_on_empty(id: i64) -> bool {
            id == 2
        }
    }
    pub mod ipc {
        pub const IDS_PER_MONITOR: usize = 10;
        pub fn workspace_id(m: usize, w: usize) -> i64 {
            (m * 10 + w) as i64 + 1
        }
    }
}
mod animation {
    pub mod workspace {
        pub fn is_switching_workspace(_: isize) -> bool {
            false
        }
        pub fn workspace_shown_immediately(_: isize, _: usize) {}
    }
}
fn setup() -> WindowManager {
    desktop_reveal::reset_opt_in_for_fixture();
    hypr::launch_workspace::clear();
    fn room(hwnd: isize) -> Workspace {
        Workspace {
            managed: vec![Window::from(hwnd)],
            ..Default::default()
        }
    }
    let first = Monitor {
        id: 1,
        workspaces: Ring {
            members: vec![
                room(12),
                Workspace::default(),
                room(13),
                Workspace::default(),
            ]
            .into(),
            selected: 0,
        },
        ..Default::default()
    };
    let second = Monitor {
        id: 2,
        workspaces: Ring {
            members: vec![room(21), Workspace::default()].into(),
            selected: 0,
        },
        ..Default::default()
    };
    WindowManager {
        monitors: Ring {
            selected: 0,
            members: vec![first, second].into(),
        },
        is_paused: false,
        desktop_presentation_owners: Some(()),
    }
}
fn contents(wm: &WindowManager) -> Vec<Vec<Vec<isize>>> {
    wm.monitors()
        .iter()
        .map(|m| {
            m.workspaces()
                .iter()
                .map(|w| w.member_windows().map(|w| w.hwnd).collect())
                .collect()
        })
        .collect()
}
fn selection(wm: &WindowManager) -> (usize, usize) {
    (
        wm.monitors()[0].focused_workspace_idx(),
        wm.monitors()[1].focused_workspace_idx(),
    )
}
fn effects() -> Vec<(isize, bool)> {
    EFFECTS.with_borrow(Clone::clone)
}

fn complete_fixture_group(wm: &mut WindowManager, outcome: Visibility) {
    HOLD_TURNS.set(false);
    let turns = TURNS.take();
    assert_eq!(turns.len(), 2);
    for (index, (hwnd, show, turn)) in turns.into_iter().enumerate() {
        fixture_finish(hwnd, show, turn, if index == 0 { outcome } else { Visibility::Applied });
    }
    let event = NATIVE_EVENTS.1.lock().unwrap().recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    wm.process_event(event).unwrap();
}

#[test]
fn press_while_native_reveal_is_pending_replays_once_through_event_owner() {
    let mut wm = setup();
    FOREGROUND.set(12);
    HOLD_TURNS.set(true);
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 1));
    // Establish the original code's foreground-turn guard too, rather than
    // just stalling the fixture's fake visibility calls before they enter.
    let visit = wm.monitors()[0].desktop_reveal.visit_id().unwrap();
    assert!(desktop_foreground::enter(visit, 12, Some(12)));
    assert!(!wm.toggle_desktop(None).unwrap());
    assert!(effects().is_empty());
    FOREGROUND.set(0);
    desktop_foreground::finish(visit, true, None);
    complete_fixture_group(&mut wm, Visibility::Applied);
    assert_eq!(selection(&wm), (0, 0));
    assert_eq!(effects(), [(21, false), (12, false), (12, true), (21, true)]);
    assert!(NATIVE_EVENTS.1.lock().unwrap().try_recv().is_err());
}

#[test]
fn deliberate_input_retires_deferred_press_but_fresh_press_still_uses_current_routes() {
    let mut wm = setup();
    HOLD_TURNS.set(true);
    assert!(wm.toggle_desktop(None).unwrap());
    assert!(!wm.toggle_desktop(None).unwrap());
    wm.monitors_mut()[1].focus_workspace(0).unwrap();
    complete_fixture_group(&mut wm, Visibility::Applied);
    assert_eq!(selection(&wm), (3, 0));
    assert_eq!(effects(), [(12, false), (21, false)]);
    FOREGROUND.set(0);
    EFFECTS.with_borrow_mut(|writes| writes.push((21, true)));
    assert!(wm.toggle_desktop(None).unwrap());
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 0));
    assert!(!effects().contains(&(12, true)));
}

#[test]
fn initial_hide_failure_on_intact_visit_rolls_back_without_an_extra_press() {
    let mut wm = setup();
    HOLD_TURNS.set(true);
    assert!(wm.toggle_desktop(None).unwrap());
    complete_fixture_group(&mut wm, Visibility::Failed);
    assert_eq!(selection(&wm), (0, 0));
    assert_eq!(effects(), [(21, false), (12, true), (21, true)]);
}

#[test]
fn raw_toggle_desktop_without_presentation_capability_does_no_work() {
    // Classic and Niri both lack the configured presentation tracker.
    let mut wm = setup();
    wm.desktop_presentation_owners = None;
    let initial = contents(&wm);
    let result = wm.process_command(SocketMessage::ToggleDesktop, std::io::sink());
    assert_eq!(result, Err("desktop reveal requires --hyprland without --niri"),
               "raw ToggleDesktop admitted an untracked manager: selection {:?}, writes {:?}",
               selection(&wm), effects());
    assert_eq!(selection(&wm), (0, 0));
    assert_eq!(contents(&wm), initial);
    assert!(effects().is_empty());
    assert!(!desktop_reveal::observes_app_input());
    assert!(!desktop_reveal::managed_presentation());
    assert!(wm.monitors().iter().all(|monitor| monitor.desktop_reveal.visit_id().is_none()
        && monitor.workspaces().iter().all(|ws| ws.drag_route_identity.get().is_none())));

    // An in-flight visibility turn must not turn this refusal into deferred work.
    let visit = modifier_drag_route::WorkspaceRouteIdentity::default().capture().unwrap();
    let mut turns = desktop_settlement::begin(visit, 1, |_| {});
    // Keep a legitimate queued press as a canary. An empty successful flight
    // retires without a receipt, so read back this exact prefix instead.
    assert_eq!(desktop_settlement::defer_press(7), Ok(true));
    let refused = wm.process_command(SocketMessage::ToggleDesktop, std::io::sink());
    let turn = turns.pop().unwrap();
    turn.enter();
    turn.finish(Visibility::Applied);
    let (_, failed, presses) = desktop_settlement::take_settled(visit).unwrap();
    assert!(!failed);
    assert_eq!(presses, [7], "raw unsupported command changed the existing press queue");
    assert_eq!(refused, Err("desktop reveal requires --hyprland without --niri"));
    assert!(!desktop_reveal::observes_app_input());
}

#[test]
fn managed_presentation_arms_only_on_a_committed_hyprland_reveal() {
    let mut armed = setup();
    assert!(!desktop_reveal::managed_presentation());
    armed.is_paused = true;
    assert!(!armed.toggle_desktop(None).unwrap());
    assert!(!desktop_reveal::managed_presentation());
    armed.is_paused = false;
    armed.process_command(SocketMessage::ToggleDesktop, std::io::sink()).unwrap();
    assert_eq!(selection(&armed), (3, 1));
    assert!(desktop_reveal::managed_presentation());
    assert!(armed.toggle_desktop(None).unwrap());
    assert!(desktop_reveal::managed_presentation());
}

#[test]
fn reveals_and_restores_two_populated_monitors_in_one_action() {
    let mut wm = setup();
    wm.monitors_mut()[0].workspaces_mut()[0]
        .managed
        .push(Window::from(16));
    wm.monitors_mut()[1].workspaces_mut()[0]
        .managed
        .push(Window::from(26));
    add_empty_output(&mut wm);
    add_empty_output(&mut wm);
    let initial = contents(&wm);
    wm.focus_monitor(1).unwrap();
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 1));
    assert_eq!(wm.focused_monitor_idx(), 1);
    assert_eq!(
        effects(),
        [(12, false), (16, false), (21, false), (26, false)]
    );
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (0, 0));
    assert_eq!(wm.focused_monitor_idx(), 1);
    assert_eq!(
        effects(),
        [
            (12, false),
            (16, false),
            (21, false),
            (26, false),
            (12, true),
            (16, true),
            (21, true),
            (26, true)
        ]
    );
    assert!(
        wm.monitors()
            .iter()
            .skip(2)
            .all(|m| m.focused_workspace_idx() == 0 && m.last_focused_workspace.is_none())
    );
    assert_eq!(contents(&wm), initial);
}

#[test]
fn navigation_aba_on_a_peer_retires_the_whole_visit() {
    let mut wm = setup();
    assert!(wm.toggle_desktop(None).unwrap());
    wm.monitors_mut()[1].focus_workspace(0).unwrap();
    wm.monitors_mut()[1].focus_workspace(1).unwrap();
    assert!(!wm.monitors()[0].desktop_reveal.is_active());
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 1));
    assert_eq!(effects(), [(12, false), (21, false)]);
    wm.monitors_mut()[0].focus_workspace(2).unwrap();
    assert!(wm.toggle_desktop(None).unwrap());
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (2, 1));
    assert_eq!(
        effects(),
        [(12, false), (21, false), (13, false), (13, true)]
    );
}

#[test]
fn origin_index_shift_is_allowed_but_peer_origin_replacement_rejects_all() {
    let mut wm = setup();
    assert!(wm.toggle_desktop(None).unwrap());
    wm.monitors_mut()[0].workspaces_mut().swap(0, 2);
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (2, 0));
    assert!(wm.toggle_desktop(None).unwrap());
    let slot = &mut wm.monitors_mut()[1].workspaces_mut()[0];
    *slot = slot.clone();
    let before = effects();
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 1));
    assert_eq!(effects(), before);
}

#[test]
fn newly_connected_empty_output_invalidates_the_prior_group() {
    let mut wm = setup();
    assert!(wm.toggle_desktop(None).unwrap());
    add_empty_output(&mut wm);
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 1));
    assert_eq!(effects(), [(12, false), (21, false)]);
}

#[test]
fn already_empty_output_is_untouched_but_its_navigation_invalidates_the_group() {
    let mut wm = setup();
    add_empty_output(&mut wm);
    let before = contents(&wm);
    assert!(wm.toggle_desktop(None).unwrap());
    let empty = &wm.monitors()[2];
    assert_eq!(empty.focused_workspace_idx(), 0);
    assert!(empty.last_focused_workspace.is_none());
    assert_eq!(contents(&wm), before);
    wm.monitors_mut()[2].focus_workspace(0).unwrap();
    assert!(!wm.monitors()[1].desktop_reveal.is_active());
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(effects(), [(12, false), (21, false)]);
}

fn add_empty_output(wm: &mut WindowManager) {
    let id = wm.monitors().len() as isize + 1;
    wm.monitors_mut().push_back(Monitor {
        id,
        workspaces: Ring {
            members: vec![Workspace::default()].into(),
            selected: 0,
        },
        ..Default::default()
    });
}

#[test]
fn unrelated_app_foreground_or_click_on_peer_invalidates_all() {
    for activate in [true, false] {
        EFFECTS.with_borrow_mut(Vec::clear);
        FOREGROUND.set(0);
        let mut wm = setup();
        assert!(wm.toggle_desktop(None).unwrap());
        if activate {
            FOREGROUND.set(29); // Ignored/unmanaged HWND: never admitted or hidden.
            desktop_foreground::observe_app(29);
        } else {
            desktop_reveal::note_app_input();
        }
        assert!(!wm.toggle_desktop(None).unwrap());
        assert_eq!(selection(&wm), (3, 1));
        assert_eq!(effects(), [(12, false), (21, false)]);
    }
}

#[test]
fn peer_admission_reveals_fresh_and_does_not_restore_stale_origins() {
    let mut wm = setup();
    wm.monitors_mut()[0].scoped_layout = Some("rows");
    wm.monitors_mut()[1].scoped_layout = Some("scrolling");
    // Fill the only eligible first-display empty slot so the group must append.
    wm.monitors_mut()[0].workspaces_mut()[3]
        .managed
        .push(Window::from(15));
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (4, 1));
    assert_eq!(wm.monitors()[0].workspaces().len(), 5);
    assert_eq!(wm.monitors()[0].workspaces()[4].scoped_layout, Some("rows"));
    // Accept a background app on the non-focused display and run the actual
    // monitor update used by window admission. Both markers lose authority.
    wm.monitors_mut()[1].workspaces_mut()[1]
        .managed
        .push(Window::from(22));
    wm.monitors_mut()[1].update_focused_workspace(None).unwrap();
    assert!(!wm.monitors()[0].desktop_reveal.is_active());
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (4, 2));
    assert_eq!(wm.monitors()[0].workspaces().len(), 5);
    assert_eq!(wm.monitors()[1].workspaces().len(), 3);
    assert_eq!(wm.monitors()[1].workspaces()[2].scoped_layout, Some("scrolling"));
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (4, 1));
    assert_eq!(
        effects(),
        [(12, false), (21, false), (22, false), (22, true)]
    );
}

#[test]
fn queued_visibility_from_an_old_group_cannot_adopt_a_new_visit() {
    let mut wm = setup();
    assert!(wm.toggle_desktop(None).unwrap());
    let old = wm.monitors()[0].desktop_reveal.visit_id().unwrap();
    assert!(wm.toggle_desktop(None).unwrap());
    assert!(wm.toggle_desktop(None).unwrap());
    let new = wm.monitors()[1].desktop_reveal.visit_id().unwrap();
    assert_ne!(old, new);
    assert!(!desktop_foreground::enter(old, 12, Some(12)));
    desktop_foreground::finish(old, true, Some(21));
    assert_eq!(desktop_foreground::accepts(new, None), Some(true));
    assert!(wm.toggle_desktop(None).unwrap());
}

#[test]
fn changing_focused_monitor_retires_the_whole_visit_even_after_return() {
    let mut wm = setup();
    assert!(wm.toggle_desktop(None).unwrap());
    wm.focus_monitor(1).unwrap();
    wm.focus_monitor(0).unwrap();
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 1));
    assert_eq!(effects(), [(12, false), (21, false)]);
}

#[test]
fn active_launcher_origin_refuses_group_and_inactive_clones_do_not_reserve() {
    let mut wm = setup();
    let original = &mut wm.monitors_mut()[1].workspaces_mut()[0];
    hypr::launch_workspace::reserve(original);
    let replacement = original.clone();
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (0, 0));
    assert!(effects().is_empty());
    wm.monitors_mut()[1].workspaces_mut()[0] = replacement;
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 1));
}

#[test]
fn active_empty_destination_is_skipped_and_unreserved_inverse_remains_usable() {
    let mut wm = setup();
    hypr::launch_workspace::reserve(&mut wm.monitors_mut()[1].workspaces_mut()[1]);
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 2));
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (0, 0));
}

#[test]
fn restore_refuses_an_origin_acquired_by_launcher_without_partial_visible_writes() {
    let mut wm = setup();
    assert!(wm.toggle_desktop(None).unwrap());
    let previous = effects();
    hypr::launch_workspace::reserve(&mut wm.monitors_mut()[1].workspaces_mut()[0]);
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (3, 1));
    assert_eq!(effects(), previous);
}

#[test]
fn refuse_to_allocate_a_workspace_with_a_configured_rule_even_without_a_startup_app() {
    let mut wm = setup();
    wm.monitors_mut()[0].workspaces_mut()[3]
        .managed
        .push(Window::from(15));
    hypr::rules::CONFIGURED_TAIL.with(|rule| rule.set(Some(5)));
    let before = contents(&wm);
    let refused = !wm.toggle_desktop(None).unwrap();
    hypr::rules::CONFIGURED_TAIL.with(|rule| rule.set(None));
    assert!(refused, "reveal allocated an explicitly configured tail workspace");
    assert_eq!(selection(&wm), (0, 0));
    assert_eq!(contents(&wm), before);
    assert!(effects().is_empty());

    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (4, 1));
}

#[test]
fn unsafe_last_display_prevents_any_earlier_allocation_hide_or_switch() {
    let mut wm = setup();
    wm.monitors_mut()[0].workspaces_mut()[3]
        .managed
        .push(Window::from(15));
    while wm.monitors()[1].workspaces().len() < 10 {
        wm.monitors_mut()[1].workspaces_mut().push_back(Workspace {
            managed: vec![Window::from(23)],
            ..Default::default()
        });
    }
    wm.monitors_mut()[1].workspaces_mut()[1]
        .managed
        .push(Window::from(22));
    let before = contents(&wm);
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (0, 0));
    assert_eq!(contents(&wm), before);
    assert!(effects().is_empty());
    wm.monitors_mut()[1].workspaces_mut()[1].managed.clear();
    assert!(wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (4, 1));
}

#[test]
fn duplicate_monitor_and_pause_never_partially_apply() {
    let mut wm = setup();
    wm.is_paused = true;
    assert!(!wm.toggle_desktop(None).unwrap());
    wm.is_paused = false;
    wm.monitors_mut()[1].id = 1;
    assert!(!wm.toggle_desktop(None).unwrap());
    assert_eq!(selection(&wm), (0, 0));
    assert!(effects().is_empty());
}
#[test]
fn grouped_return_same_owner_failure_reaches_wm_result_without_replay() {
    let mut wm = setup();
    assert!(wm.toggle_desktop(None).unwrap());
    HOLD_TURNS.set(true);
    assert!(wm.toggle_desktop(None).unwrap());
    assert!(!wm.toggle_desktop(None).unwrap(), "distinct press was queued during return");
    HOLD_TURNS.set(false);
    let turns = TURNS.take();
    assert!(turns.len() >= 2 && turns.iter().all(|(_, show, _)| *show));
    let failing = turns[0].0;
    for (i, (hwnd, show, turn)) in turns.into_iter().enumerate() {
        fixture_finish(hwnd, show, turn, if i == 0 { Visibility::Failed } else { Visibility::Applied });
    }
    let event = NATIVE_EVENTS.1.lock().unwrap().recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    let result = wm.process_event(event);
    assert!(result.is_err(), "failed desktop return was reported as successful");
    assert!(!WindowsApi::is_window_visible(failing));
    assert!(wm.monitors().iter().all(|m| m.desktop_reveal.group().is_none()));
    assert!(wm.toggle_desktop(None).unwrap(), "failure left settlement ingress wedged");
}
