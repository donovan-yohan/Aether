#![allow(dead_code, unused_imports, unused_variables)]
extern crate self as tracing;
macro_rules! trace_stub { ($($tt:tt)*) => {} }
pub(crate) use trace_stub as info;
pub(crate) use trace_stub as warn;
use std::sync::{Arc, LazyLock, Mutex as StdMutex, MutexGuard, OnceLock};
struct Mutex<T>(StdMutex<T>);
impl<T> Mutex<T> {
    const fn new(value: T) -> Self { Self(StdMutex::new(value)) }
    fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap_or_else(|err| err.into_inner()) }
}
mod core {
    pub enum SocketMessage { FocusWorkspaceNumber(usize), FocusMonitorWorkspaceNumber(usize, usize) }
}
mod ipc { IPC_CAPACITY }
fn numbered_workspaces() -> bool { true }
#[derive(Clone, Default)]
struct Workspace { items: Vec<isize>, monocle_container: Option<()> }
impl Workspace {
    fn containers(&self) -> &[isize] { &self.items }
    fn floating_windows(&self) -> &[isize] { &[] }
    fn is_empty(&self) -> bool { self.items.is_empty() }
}
struct Monitor { active: usize, workspaces: Vec<Workspace> }
impl Monitor {
    fn focused_workspace_idx(&self) -> usize { self.active }
    fn workspaces(&self) -> &[Workspace] { &self.workspaces }
    fn numbered_temporary_workspace_available(&self, _: usize, slot: usize) -> bool {
        slot < ipc::IDS_PER_MONITOR && slot != self.active
            && self.workspaces.get(slot).is_none_or(Workspace::is_empty)
    }
}
struct WindowManager { is_paused: bool, reject: bool, noop: bool, calls: usize, monitor: Monitor }
impl WindowManager {
    fn focused_monitor_idx(&self) -> usize { 0 }
    fn focused_monitor(&self) -> Option<&Monitor> { Some(&self.monitor) }
    fn monitors(&self) -> &[Monitor] { std::slice::from_ref(&self.monitor) }
    fn process_command(&mut self, msg: core::SocketMessage, _: impl std::io::Write) -> Result<(), &'static str> {
        self.calls += 1;
        let slot = match msg {
            core::SocketMessage::FocusWorkspaceNumber(slot) => slot,
            core::SocketMessage::FocusMonitorWorkspaceNumber(monitor, slot) => { assert_eq!(monitor, 0); slot },
        };
        if slot >= ipc::IDS_PER_MONITOR || self.reject { return Err("focus refused"); }
        if !self.noop {
            if self.monitor.workspaces.len() <= slot { self.monitor.workspaces.resize_with(slot + 1, Workspace::default); }
            self.monitor.active = slot;
        }
        Ok(())
    }
}
mod process_command {
    use super::*;
    pub(super) fn run_command(wm: &Arc<Mutex<WindowManager>>, msg: core::SocketMessage) -> Result<(), &'static str> {
        wm.lock().process_command(msg, std::io::sink())
    }
}
mod special {
    use super::*;
    #[derive(Default)]
    struct Canvas { shown: bool, at: Option<(usize, usize)>, back: Option<usize>, hwnds: Vec<isize>, signaled: bool, visit: u64 }
    static CANVAS: LazyLock<Mutex<Canvas>> = LazyLock::new(|| Mutex::new(Canvas::default()));
    static CANVAS_WM: OnceLock<Arc<Mutex<WindowManager>>> = OnceLock::new();
    static CANVAS_TRANSITION: Mutex<()> = Mutex::new(());
    struct WindowsApi;
    impl WindowsApi { fn is_window(_: isize) -> bool { true } }
    fn ensure_desk(_: &mut Canvas) {}
    fn signal(canvas: &mut Canvas, shown: bool) { canvas.signaled = shown; }
    fn slide(_: &Arc<Mutex<WindowManager>>, _: Vec<isize>, _: bool, _: bool) {}
    fn canvas_announce(_: &Arc<Mutex<WindowManager>>) {}
    static HELD: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(vec![]);
    fn hold_leave_worker(worker: impl FnOnce() + Send + 'static) { HELD.lock().push(Box::new(worker)); }
    CANVAS_OBSERVER_BODY
    CANVAS_TOGGLE_BODY

    fn setup(count: usize) -> Arc<Mutex<WindowManager>> {
        *CANVAS.lock() = Canvas::default();
        Arc::new(Mutex::new(WindowManager { is_paused: false, reject: false, noop: false, calls: 0,
            monitor: Monitor { active: 0, workspaces: vec![Workspace { items: vec![12], ..Workspace::default() }; count] }
        }))
    }
    fn assert_hidden() {
        let canvas = CANVAS.lock();
        assert!(!canvas.shown, "focus refusal nevertheless published Canvas");
        assert_eq!(canvas.at, None);
        assert_eq!(canvas.back, None);
        assert!(!canvas.signaled);
    }
    #[test] fn full_monitor_refuses_without_attempting_an_out_of_range_focus() {
        let wm = setup(ipc::IDS_PER_MONITOR);
        canvas_toggle(&wm);
        assert_hidden();
        assert_eq!(wm.lock().calls, 0);
    }
    #[test] fn focus_error_or_successful_noop_does_not_publish_canvas() {
        for reject in [true, false] {
            let wm = setup(1);
            wm.lock().reject = reject;
            wm.lock().noop = !reject;
            canvas_toggle(&wm);
            assert_hidden();
            assert_eq!(wm.lock().calls, 1);
        }
    }
    #[test] fn successful_exact_selection_publishes_route() {
        let wm = setup(1);
        canvas_toggle(&wm);
        let canvas = CANVAS.lock();
        assert_eq!(wm.lock().monitor.active, 1);
        assert!(canvas.shown && canvas.signaled);
        assert_eq!(canvas.at, Some((0, 1)));
        assert_eq!(canvas.back, Some(0));
    }
    #[test] fn delayed_departure_cannot_hide_a_new_visit_to_the_same_slot() {
        let wm = setup(1);
        assert!(CANVAS_WM.set(wm.clone()).is_ok());
        canvas_toggle(&wm);
        assert_eq!(CANVAS.lock().at, Some((0, 1)));
        let depart = || {
            let mut manager = wm.lock(); // production observer is called with WM held
            manager.process_command(core::SocketMessage::FocusWorkspaceNumber(2), std::io::sink()).unwrap();
            canvas_workspace_shown(0, 2);
        };
        let release = || {
            let worker = HELD.lock().pop().expect("workspace departure must queue a hide");
            worker();
        };
        depart(); // hold A's worker
        canvas_toggle(&wm); // close A explicitly
        assert_hidden();
        assert_eq!(wm.lock().monitor.active, 0);
        canvas_toggle(&wm); // reopen the very same slot
        assert_eq!(CANVAS.lock().at, Some((0, 1)));
        assert_eq!(CANVAS.lock().back, Some(0));
        release();
        assert!(CANVAS.lock().signaled, "stale departure hid a newer Canvas visit on the same slot");
        assert!(CANVAS.lock().shown);
        assert_eq!(CANVAS.lock().at, Some((0, 1)));
        assert_eq!(CANVAS.lock().back, Some(0));
        depart(); // B's own worker still hides it without going back
        release();
        assert_hidden();
        assert_eq!(wm.lock().monitor.active, 2);
        assert!(HELD.lock().is_empty());
    }
}
