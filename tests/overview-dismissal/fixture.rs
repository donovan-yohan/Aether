#![allow(
    non_snake_case,
    dead_code,
    unused_variables,
    unused_mut,
    improper_ctypes_definitions
)]
use std::sync::{LazyLock, Mutex, MutexGuard};
struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    fn lock(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}
#[derive(Default)]
struct State {
    fg: isize,
    cap: isize,
    releases: usize,
    late: i32,
    replacement: bool,
    parked: bool,
    refused: bool,
    deny_activation: bool,
    show_flags: Vec<u32>,
    attempts: Vec<isize>,
    destroyed: Vec<isize>,
    moves: usize,
}
static STATE: LazyLock<Lock<State>> = LazyLock::new(|| Lock(Mutex::new(State::default())));
#[derive(Clone, Copy, PartialEq)]
struct HWND(isize);
struct WPARAM(usize);
struct LPARAM(isize);
struct LRESULT(isize);
#[derive(Clone, Copy)]
struct POINT;
struct WindowsApi;
impl WindowsApi {
    fn foreground_window() -> Result<isize, ()> {
        let h = STATE.lock().fg;
        (h != 0).then_some(h).ok_or(())
    }
    fn window_thread_process_id(h: isize) -> (u32, u32) {
        (h as u32, if STATE.lock().replacement { 22 } else { 11 })
    }
}
struct Window {
    hwnd: isize,
}
impl Window {
    fn visible_workspace_owner(self) -> Option<(u32, u32)> {
        Some(WindowsApi::window_thread_process_id(self.hwnd))
    }
}
mod park {
    pub fn is_parked(_: isize) -> bool {
        super::STATE.lock().parked
    }
}
trait NativeBool { fn as_bool(self) -> bool; }
impl NativeBool for bool { fn as_bool(self) -> bool { self } }
unsafe fn SetForegroundWindow(h: HWND) -> bool {
    let mut s = STATE.lock();
    assert!(s.destroyed.is_empty(), "late focus after teardown");
    s.attempts.push(h.0);
    if s.deny_activation {
        return false;
    }
    s.fg = h.0;
    true
}
unsafe fn SetCapture(h: HWND) {
    STATE.lock().cap = h.0
}
unsafe fn GetCapture() -> HWND {
    HWND(STATE.lock().cap)
}
unsafe fn ReleaseCapture() {
    let mut s = STATE.lock();
    s.releases += 1;
    s.cap = 0;
}
const WM_LBUTTONDOWN: u32 = 1;
const WM_LBUTTONUP: u32 = 2;
const WM_CAPTURECHANGED: u32 = 3;
const WM_CANCELMODE: u32 = 4;
const WM_CLOSE: u32 = 5;
const WM_DISPLAYCHANGE: u32 = 6;
const WM_DESTROY: u32 = 7;
const WM_RBUTTONDOWN: u32 = 8;
enum Input {
    Press(isize, POINT),
    Release(isize, POINT),
    LostCapture,
    Cancel,
}
fn pump() {}
mod quit { pub fn requested() -> bool { false } }
fn point_of(_: LPARAM) -> POINT {
    POINT
}
static CAPTURED: Lock<Option<(isize, POINT, bool)>> = Lock(Mutex::new(None));
static INPUT: Lock<Vec<Input>> = Lock(Mutex::new(vec![]));
struct Surface {
    ready: bool,
    screens: Vec<(isize, ())>,
}
static EDIT_SURFACE: Lock<Surface> = Lock(Mutex::new(Surface {
    ready: false,
    screens: vec![],
}));
struct Screen {
    overlay: isize,
    view: View,
    zoom_into: usize,
}
#[derive(Default)]
struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
struct View {
    focused_workspace: usize,
    size: Bounds,
    focused: bool,
    numbered: bool,
    workspaces: Vec<Ws>,
}
struct Ws {
    focused: Option<isize>,
    numbered_selection: Option<u32>,
}
impl Screen {
    fn place(&self, _: f64) {}
    fn destroy(self) {
        /*RETIRE*/
    }
}
unsafe fn DestroyWindow(h: HWND) -> Result<(), ()> {
    STATE.lock().destroyed.push(h.0);
    callback(h, WM_DESTROY, WPARAM(0), LPARAM(0));
    Ok(())
}
fn highlight_target(_: Option<(isize, usize)>) {}
fn select_numbered_workspace(_: u32, _: Option<isize> /*SELECT_ARGS*/) -> bool {
    !STATE.lock().refused
}
// Consumer behavior is exercised separately by selection-host.py. This fixture isolates
// the close transaction, including its rejected-selection and teardown continuations.
#[cfg(guarded_selection)]
fn select_workspace(_: &(), screens: &[Screen], _: u32, numbered: bool,
                    clicked: Option<(isize,(u32,u32))>, original_card: bool) -> bool {
    if (numbered && STATE.lock().refused) || (original_card && clicked.is_none()) { return false; }
    restore_if_owned(screens, clicked);
    true
}
mod hypr {
    pub mod special { pub fn ordinary_focus_requested() {} }
    pub fn numbered_workspaces() -> bool {
        false
    }
}
enum SocketMessage {
    FocusMonitorWorkspaceNumber(usize, usize),
}
fn send(_: &SocketMessage) -> bool {
    true
}
enum WindowManagerEvent {
    OverviewDrop(isize),
}
mod winevent_listener {
    pub fn event_tx() -> SelfTx {
        SelfTx
    }
    pub struct SelfTx;
    impl SelfTx {
        pub fn send(&self, _: super::WindowManagerEvent) {
            super::STATE.lock().moves += 1;
        }
    }
}
const SWP_NOACTIVATE: u32 = 16;
const SWP_SHOWWINDOW: u32 = 64;
const HWND_TOPMOST: HWND = HWND(-1);
unsafe fn SetWindowPos(
    h: HWND,
    _: Option<HWND>,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
    flags: u32,
) -> Result<(), ()> {
    let mut s = STATE.lock();
    s.show_flags.push(flags);
    if flags & SWP_NOACTIVATE == 0 {
        s.fg = h.0;
    }
    Ok(())
}
fn animate(s: &[Screen], opening: bool) {
    let late = STATE.lock().late;
    if !opening && (late == 6 || late == 7) {
        callback(HWND(s[0].overlay), if late == 6 { WM_CLOSE } else { WM_DISPLAYCHANGE }, WPARAM(0), LPARAM(0));
    }
    if late == 3 && opening {
        callback(HWND(s[1].overlay), WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0));
    }
    if late == 1 {
        STATE.lock().fg = 88;
    }
    if late == 2 {
        callback(HWND(s[0].overlay), WM_LBUTTONDOWN, WPARAM(0), LPARAM(0));
    }
}
fn open(fg: isize, late: i32, deny: bool) {
    *STATE.lock() = State {
        fg,
        late,
        deny_activation: deny,
        ..Default::default()
    };
    INPUT.lock().clear();
    EDIT_SURFACE.lock().ready = false;
    let previous = Some(11);
    let return_to = Some((11, (11, 11)));
    let screens: Vec<_> = [31, 32]
        .map(|overlay| Screen {
            overlay,
            view: View {
                focused_workspace: 0,
                size: Bounds::default(),
                focused: overlay == 32,
                numbered: false,
                workspaces: vec![],
            },
            zoom_into: 0,
        })
        .into(); /*OPEN*/
}
#[test]
fn opening_requests_one_keyboard_owner_without_activating_peer_surfaces() {
    open(11, 0, false);
    assert_eq!(STATE.lock().show_flags, [80, 80]);
    assert_eq!(STATE.lock().attempts, [32]);
    assert!(EDIT_SURFACE.lock().ready);
}
#[test]
fn activation_denied_does_not_publish_interactive_overlays() {
    open(11, 0, true);
    assert!(!EDIT_SURFACE.lock().ready);
}
#[test]
fn changed_foreground_during_open_does_not_request_keyboard_ownership() {
    open(88, 0, false);
    assert!(STATE.lock().attempts.is_empty());
    assert!(!EDIT_SURFACE.lock().ready);
}
#[test]
fn display_change_during_open_survives_transition_to_wait() {
    open(11, 3, false);
    assert!(!EDIT_SURFACE.lock().ready);
    assert!(INPUT.lock().iter().any(|x| matches!(x, Input::Cancel)));
}
#[test]
fn close_or_display_change_on_either_surface_cancels_the_session() {
    EDIT_SURFACE.lock().screens = vec![(31, ()), (32, ())];
    for msg in [WM_CLOSE, WM_DISPLAYCHANGE, WM_DESTROY] {
        for h in [31, 32] {
            INPUT.lock().clear();
            EDIT_SURFACE.lock().ready = true;
            callback(HWND(h), msg, WPARAM(0), LPARAM(0));
            assert!(!EDIT_SURFACE.lock().ready);
            assert!(matches!(&INPUT.lock()[..], [Input::Cancel]));
        }
    }
}
/*CB*/
/*HELPERS*/
fn session(
    mut chosen: Option<(usize, usize, Option<isize>)>,
    intent: Option<isize>,
    fg: isize,
    late: i32,
    numbered: bool,
    replacement: bool,
    parked: bool,
) {
    *STATE.lock() = State {
        fg: 11,
        ..Default::default()
    };
    *CAPTURED.lock() = None;
    INPUT.lock().clear();
    let wm = ();
    #[cfg(snapshot_owner)]
    let chosen = chosen.map(|(m, w, window)| (m, w, window.map(|h| (h, WindowsApi::window_thread_process_id(h)))));
    /*ENTRY*/
    let mut screens: Vec<_> = [31, 32]
        .map(|overlay| Screen {
            overlay,
            view: View {
                focused_workspace: 0,
                size: Bounds::default(),
                focused: overlay == 32,
                numbered,
                workspaces: if late == 5 {
                    vec![]
                } else {
                    vec![Ws {
                        focused: None,
                        numbered_selection: Some(42),
                    }]
                },
            },
            zoom_into: 0,
        })
        .into();
    {
        let mut s = STATE.lock();
        s.fg = fg;
        s.late = late;
        s.replacement = replacement;
        s.parked = parked;
        s.refused = late != 4;
        s.cap = 32;
    }
    *CAPTURED.lock() = Some((32, POINT, false));
    EDIT_SURFACE.lock().screens = vec![(31, ()), (32, ())];
    EDIT_SURFACE.lock().ready = true;
    for _ in 0..1 {
        let press = Some(String::new());
        /*CLOSE*/
    }
    assert_eq!(STATE.lock().destroyed, [31, 32]);
    assert!(EDIT_SURFACE.lock().screens.is_empty());
    assert!(!EDIT_SURFACE.lock().ready);
}
#[test]
fn cancel_transfers_to_original_before_removing_both_overlays() {
    session(None, None, 32, 0, false, false, false);
    assert_eq!(STATE.lock().attempts, [11]);
    assert_eq!(STATE.lock().releases, 1);
}
#[test]
fn close_or_display_change_after_click_refuses_selection_and_retires_both_surfaces() {
    for late in [6, 7] {
        session(Some((0, 0, Some(22))), None, 31, late, false, false, false);
        assert_eq!(STATE.lock().attempts, [11]);
    }
}
#[test]
fn closing_pump_cannot_recapture() {
    session(None, None, 31, 2, false, false, false);
    assert_eq!(STATE.lock().cap, 0);
    assert!(CAPTURED.lock().is_none());
}
#[test]
fn external_foreground_and_unknown_foreground_are_preserved() {
    for fg in [88, 0] {
        session(None, None, fg, 0, false, false, false);
        assert!(STATE.lock().attempts.is_empty());
    }
    session(None, None, 31, 1, false, false, false);
    assert!(STATE.lock().attempts.is_empty());
}
#[test]
fn stale_or_parked_return_window_is_not_activated() {
    for (r, p) in [(true, false), (false, true)] {
        session(None, None, 31, 0, false, r, p);
        assert!(STATE.lock().attempts.is_empty());
    }
}
#[test]
fn selected_window_does_not_steal_later_external_activation() {
    session(Some((0, 0, Some(22))), None, 31, 1, false, false, false);
    assert!(STATE.lock().attempts.is_empty());
}
#[test]
fn positive_selected_window_and_accepted_move_do_not_restore_previous() {
    session(Some((0, 0, Some(22))), None, 31, 0, false, false, false);
    assert_eq!(STATE.lock().attempts, [22]);
    session(None, Some(22), 88, 0, false, false, false);
    assert!(STATE.lock().attempts.is_empty());
    assert_eq!(STATE.lock().moves, 1);
}
#[test]
fn empty_numbered_placeholder_cannot_panic_and_orphan_the_worker() {
    session(Some((0, 0, None)), None, 31, 5, true, false, false);
    assert_eq!(STATE.lock().attempts, [11]);
}
#[test]
fn same_visible_card_keeps_original_and_an_accepted_peer_does_not() {
    for numbered in [false, true] {
        session(Some((1, 0, None)), None, 32, 4, numbered, false, false);
        assert_eq!(STATE.lock().attempts, [11]);
        session(Some((0, 0, None)), None, 32, 4, numbered, false, false);
        assert!(STATE.lock().attempts.is_empty());
    }
}
#[test]
fn refused_numbered_selection_returns_original() {
    session(Some((0, 0, None)), None, 31, 0, true, false, false);
    assert_eq!(STATE.lock().attempts, [11]);
}
#[test]
fn capture_not_owned_anymore_is_not_released() {
    *CAPTURED.lock() = Some((31, POINT, false));
    STATE.lock().cap = 44;
    clear_capture();
    assert_eq!(STATE.lock().cap, 44);
    assert!(CAPTURED.lock().is_none());
}
