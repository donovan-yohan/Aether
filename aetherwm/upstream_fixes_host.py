"""Run selected production Rust branches with host substitutes for the Win32 effects."""
from pathlib import Path
import subprocess
import tempfile

src = Path(__file__).resolve().parent / 'komorebi/src'


def cut(source, start, end):
    at = source.index(start)
    return source[at:source.index(end, at + len(start))]


ipc = (src / 'hypr/ipc.rs').read_text()
rules = (src / 'hypr/rules.rs').read_text()
dispatch = (src / 'hypr/dispatch.rs').read_text()
conf = (src / 'hypr/conf.rs').read_text()
animation = (src / 'animation/workspace.rs').read_text()
mouse = (src / 'hypr/binds.rs').read_text()
press = cut(mouse, '            let binds = matching(Trigger::Button', '                if !applied {')
prefix = cut((src / 'hypr/display_layout.rs').read_text(), 'pub(super) const PREFIX:', '\n')
program = r'''
#![allow(dead_code, non_snake_case)]
use std::sync::{Mutex, MutexGuard, RwLock};
use std::time::Duration;

// Simulate a short-name-capable volume and a volume with no aliases.
struct PCWSTR(*const u16);
mod windows { pub mod Win32 { pub mod Storage { pub mod FileSystem {
    use crate::PCWSTR;
    fn convert(input: PCWSTR, buf: &mut [u16], long: bool) -> u32 {
        let raw: Vec<_> = (0..100).map(|i| unsafe { *input.0.add(i) }).take_while(|u| *u != 0).collect();
        let path = String::from_utf16(&raw).unwrap();
        let alias = match path.as_str() {
            r"C:\Users\User Name\Temp" | r"C:\Users\USERNA~1\Temp" =>
                if long { r"C:\Users\User Name\Temp" } else { r"C:\Users\USERNA~1\Temp" },
            r"C:\Temp" => r"C:\TEMP",
            _ => return if long { 0 } else { buf.len() as u32 + 1 },
        };
        let encoded: Vec<_> = alias.encode_utf16().collect();
        buf[..encoded.len()].copy_from_slice(&encoded);
        encoded.len() as u32
    }
    pub unsafe fn GetShortPathNameW(p: PCWSTR, out: Option<&mut [u16]>) -> u32 { convert(p,out.unwrap(),false) }
    pub unsafe fn GetLongPathNameW(p: PCWSTR, out: Option<&mut [u16]>) -> u32 { convert(p,out.unwrap(),true) }
}}}}
/*aliases*/
mod tracing {
    macro_rules! info { ($($t:tt)*) => {} }
    pub(crate) use info;
}
fn socket_dir() -> String { "C:/Users/User Name/Temp/hypr/Session-one-001".into() }
fn on_request_client(_: isize) -> bool { true }
fn on_event_client(_: isize) -> bool { false }
#[test] fn both_sockets_are_served_for_each_spelling() {
    let pipes = std::cell::RefCell::new(Vec::new());
    let serve = |name: Vec<u16>, handler: fn(isize) -> bool| {
        pipes.borrow_mut().push((String::from_utf16(&name).unwrap(), handler(0)));
    };
    /*listen*/
    let expected: Vec<_> = ["User Name", "USERNA~1"].into_iter().flat_map(|user| {
        let base = format!(r"\\.\pipe\C:/Users/{user}/Temp/hypr/Session-one-001");
        [(format!("{base}/.socket.sock\0"), true), (format!("{base}/.socket2.sock\0"), false)]
    }).collect();
    assert_eq!(pipes.into_inner(), expected);
}
#[test] fn runtime_aliases_keep_the_instance_literal() {
    let long = "C:/Users/User Name/Temp/hypr/Session-one-001";
    let short = "C:/Users/USERNA~1/Temp/hypr/Session-one-001";
    assert_eq!(runtime_aliases(long), [short]);
    assert_eq!(runtime_aliases(short), [long]);
    assert_eq!(runtime_aliases(&format!("{long}/hypr/child")), [format!("{short}/hypr/child")]);
    assert!(runtime_aliases("C:/Temp/hypr/session").is_empty());
    assert!(runtime_aliases("C:/Other/hypr/session").is_empty());
}

#[derive(Clone,Copy)] struct Instant(u64);
thread_local! { static FLUSHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
impl Instant {
    fn now() -> Self { assert!(FLUSHED.get()); Self(1000) }
    fn elapsed(&self) -> Duration { Duration::from_millis(1000 - self.0) }
}
struct Move { strip_target: Option<()> }
struct Command { windows: Vec<Move> }
enum Job { Windows(Command), Workspace(()) }
struct Animation { started: Instant, duration: Duration, windows: bool }

unsafe fn DwmFlush() -> Result<(), ()> { FLUSHED.set(true); Ok(()) }
/*gesture*/
fn retarget(job: Job, age_ms: u64) -> (u64, u128) {
    FLUSHED.set(false);
    let make = |age| Animation { started: Instant(1000 - age), duration: Duration::from_millis(240), windows: true };
    let previous = Some(make(age_ms));
    /*hurried*/
    let mut animation = make(32);
    /*clock*/
    (animation.started.0, animation.duration.as_millis())
}
#[test] fn ordinary_swap_uses_visible_clock_and_one_gesture_duration() {
    let moves = || Job::Windows(Command { windows: vec![Move { strip_target: None }] });
    assert_eq!(retarget(moves(), 119), (1000,240));
    assert_eq!(retarget(moves(), 120), (1000,120));
    assert_eq!(retarget(moves(), 240), (1000,240));
    let strip = Job::Windows(Command { windows: vec![Move { strip_target: Some(()) }] });
    assert_eq!(retarget(strip, 10), (968,120));
    assert_eq!(retarget(Job::Workspace(()), 10), (968,240));
}

#[test] fn ordinary_button_actions_keep_config_order_and_do_not_start_drags() {
    struct Flags { mouse: bool }
    struct Bind { flags: Flags, action: u8, dispatcher: &'static str }
    enum MouseDrag { Move, Resize }
    struct Drag;
    impl Drag {
        fn begin(_: MouseDrag, _: u32, _: isize, _: ()) -> Result<Option<Self>, ()> { unreachable!() }
    }
    static DRAG: Lock<Option<Drag>> = Lock(Mutex::new(None));
    struct Info { pt: () }
    let info = Info { pt: () };
    let button = 1;
    let root_window_at = |_: ()| 0;
    let draggable = |_: isize| false;
    let binds = [false, true, false].into_iter().enumerate()
        .map(|(action, mouse)| Bind { flags: Flags { mouse }, action: action as u8, dispatcher: "movewindow" }).collect::<Vec<_>>();
    let mut calls = Vec::new();
    let mut queue = |bind: &Bind| calls.push(bind.action);
    /*click*/
    assert!(applied);
    assert!(DRAG.lock().is_none());
    assert_eq!(calls, [0,2]);
}
struct Lock<T>(Mutex<T>);
impl<T> Lock<T> { fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() } }
static WM: Lock<Option<u32>> = Lock(Mutex::new(Some(42)));
static PHASE: (Mutex<u8>, std::sync::Condvar) = (Mutex::new(0), std::sync::Condvar::new());
static STEPS: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn advance(n: u8) {
    *PHASE.0.lock().unwrap() = n;
    PHASE.1.notify_all();
}
fn wait_for(n: u8) {
    let (phase, _) = PHASE.1.wait_timeout_while(PHASE.0.lock().unwrap(), Duration::from_secs(3), |p| *p < n).unwrap();
    assert!(*phase >= n, "missing dispatch phase {n}");
}
// Observe the second client's actual contention rather than waiting for a scheduling delay.
struct DispatchLock(Mutex<()>);
impl DispatchLock {
    const fn new(_: ()) -> Self { Self(Mutex::new(())) }
    fn lock(&self) -> MutexGuard<'_, ()> {
        if let Ok(guard) = self.0.try_lock() { return guard; }
        advance(2);
        self.0.lock().unwrap()
    }
}
fn run_dispatch(wm: &u32, d: &str, arg: &str) -> Result<(), &'static str> {
    assert_eq!((*wm, d), (42, "resizeactive"));
    assert!(WM.0.try_lock().is_ok(), "dispatch still holds the registry lock");
    STEPS.lock().unwrap().push(format!("delta {arg}"));
    if arg == "40" { advance(1); wait_for(2); } else { advance(2); }
    STEPS.lock().unwrap().push(format!("resize {arg}"));
    Err("refused")
}
mod lua {
    pub fn merge(_: &std::path::Path, _: &mut super::conf::HyprConf) { unreachable!() }
    pub fn translate_call(_: &str) -> (String, String) { unreachable!() }
}
use ipc::client;
mod ipc {
    use super::*;
    pub fn client(args: &str) -> String {
        match "dispatch" { /*dispatch*/ _ => unreachable!() }
    }
}
#[test] fn dispatch_releases_registry_but_serializes_complete_requests() {
    let first = std::thread::spawn(|| client("resizeactive 40"));
    wait_for(1);
    let second = std::thread::spawn(|| client("resizeactive 100"));
    assert_eq!(first.join().unwrap(), "error: refused");
    assert_eq!(second.join().unwrap(), "error: refused");
    assert_eq!(*STEPS.lock().unwrap(), ["delta 40", "resize 40", "delta 100", "resize 100"]);
}

mod display_layout { /*prefix*/ }
mod conf { /*conf*/ }
#[test] fn colon_in_class_preserves_v2_and_display_layout_admission() {
    let c = conf::HyprConf::parse_str("windowrule = float, ^(amule:.+)$\nwindowrule = center, initial_title:^a:b$\nwindowrulev2 = center, floating:1, class:.*", std::path::Path::new("."));
    assert!(c.errors.is_empty());
    assert_eq!(c.window_rules[0].matchers, [("class".into(), "^(amule:.+)$".into())]);
    assert_eq!(c.window_rules[1].matchers, [("initial_title".into(), "^a:b$".into())]);
    assert_eq!(c.window_rules[2].matchers[0].0, "floating");
}

mod rules {
    use super::*;
    struct WorkspaceRule { id: i64, on_created_empty: Option<String> }
    static LAST_EMPTY: Lock<Option<i64>> = Lock(Mutex::new(None));
    static WORKSPACE_RULES: std::sync::LazyLock<Rules> = std::sync::LazyLock::new(||
        Rules(RwLock::new(vec![WorkspaceRule { id: 3, on_created_empty: Some("terminal".into()) }])));
    struct Rules(RwLock<Vec<WorkspaceRule>>);
    impl Rules { fn read(&self) -> std::sync::RwLockReadGuard<'_, Vec<WorkspaceRule>> { self.0.read().unwrap() } }
    /*shown*/
}
mod binds {
    thread_local! { pub static INVALID_DISPATCHER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    pub static CALLS: super::Lock<Vec<String>> = super::Lock(super::Mutex::new(vec![]));
    pub fn exec(command: &str) { CALLS.lock().push(command.to_string()); }
}
#[test] fn empty_workspace_once_per_visit() {
    for (id, empty) in [(3,true),(3,true),(4,false),(3,true),(4,true),(3,true),(3,false),(3,true)] {
        rules::workspace_shown(id, empty);
    }
    assert_eq!(*binds::CALLS.lock(), ["terminal"; 4]);
}

#[derive(Debug,PartialEq)] enum SocketMessage { ToggleMaximize, ToggleMonocle }
#[derive(Debug,PartialEq)] enum Action { Wm(Vec<SocketMessage>), Nothing, Unsupported(String) }
fn fullscreen(arg: &str) -> Action {
    let wm = |m| Action::Wm(vec![m]);
    match "fullscreen" { /*fullscreen*/ _ => unreachable!() }
}
#[test] fn fullscreen_state_only_does_not_change_geometry() {
    assert_eq!(fullscreen("0"), Action::Wm(vec![SocketMessage::ToggleMaximize]));
    assert_eq!(fullscreen("1"), Action::Wm(vec![SocketMessage::ToggleMonocle]));
    assert_eq!(fullscreen("2"), Action::Nothing);
    assert!(matches!(fullscreen("oops"), Action::Unsupported(_)));
}
'''
pieces = {
    'aliases': cut(ipc, 'fn runtime_aliases(', 'fn create_pipe('),
    'listen': cut(ipc, '    let dir = socket_dir();', '    super::extra::watch_urgent();').replace('#[cfg(windows)]', ''),
    'gesture': cut(animation, 'const SAME_GESTURE:', '\n'),
    'hurried': cut(animation, '            let ordinary_move =', '            let overlay = match overlays'),
    'clock': cut(animation, '            if let Some(mut animation) = animation {', '                if let Some(old) = stats.remove(&hmonitor)').split('{',1)[1],
    'click': press[press.index('let mut applied ='):],
    'dispatch': cut(ipc, '        "dispatch" => {', '        "getoption" =>').replace('Mutex<()> = Mutex::new(())', 'DispatchLock = DispatchLock::new(())'),
    'prefix': prefix,
    'conf': cut(conf, 'use std::collections::BTreeMap;', '#[cfg(test)]\nmod real_config'),
    'shown': cut(rules, 'pub fn workspace_shown(', '\n#[cfg(test)]'),
    'fullscreen': cut(dispatch, '        "fullscreen" => match arg', '        "fullscreenstate" =>'),
}
for marker, body in pieces.items():
    program = program.replace(f'/*{marker}*/', body)
with tempfile.TemporaryDirectory(prefix='aether-fixes-') as tmp:
    harness = Path(tmp) / 'host.rs'
    binary = Path(tmp) / 'host'
    harness.write_text(program)
    subprocess.run(['rustc', '--edition=2024', '--test', str(harness), '-o', str(binary)], check=True)
    subprocess.run([str(binary)], check=True, timeout=15)