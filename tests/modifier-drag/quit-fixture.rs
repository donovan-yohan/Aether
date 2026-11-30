fn hold_lane(hwnd: isize) -> Sender<()> {
    let (entered, entry) = channel();
    let (release, blocked) = channel();
    placement_lane::dispatch(
        hwnd,
        false,
        None,
        move || {
            entered.send(()).unwrap();
            blocked.recv_timeout(WATCHDOG).unwrap();
        },
        |_| {},
    );
    entry.recv_timeout(WATCHDOG).unwrap();
    release
}

fn hold_native(hwnd: isize, effect: i32) -> (Receiver<()>, Sender<()>) {
    let (entered, entry) = channel();
    let (release, blocked) = channel();
    assert!(
        HELD_NATIVE
            .lock()
            .unwrap()
            .replace((hwnd, effect, entered, blocked))
            .is_none()
    );
    (entry, release)
}

fn start_exit(wm: Arc<Lock<WindowManager>>, request: quit::Request) -> Receiver<i32> {
    let (exit, exited) = channel();
    DEACTIVATED.store(false, Ordering::SeqCst);
    std::fs::write(DATA_DIR.join("komorebi.sock"), "fixture socket").unwrap();
    std::thread::spawn(move || {
        let dumped_state = DATA_DIR.join("state.json");
        let exit_at_main_boundary = |code| exit.send(code).unwrap();
        // Insert the actual main tail, replacing only the irreversible exit sink.
        MAIN_EXIT_TAIL!();
    });
    exited
}

fn held_final_restore(hwnd: isize, effect: i32, request: quit::Request) {
    let wm = Arc::new(Lock(Mutex::new(WindowManager(vec![(
        Window { hwnd },
        false,
    )]))));
    let (admitted, admission) = channel();
    assert!(ADMITTED.lock().unwrap().replace((hwnd, admitted)).is_none());
    let predecessor = hold_lane(hwnd);
    let unrelated = hold_lane(hwnd + 1000);
    let (native_entered, native_release) = hold_native(hwnd, effect);
    let exit = start_exit(wm.clone(), request);
    admission.recv_timeout(WATCHDOG).unwrap();
    assert!(writes(hwnd).is_empty());
    assert!(wm.0.try_lock().is_ok(), "waiting under WM lock");
    assert!(HIDDEN_HWNDS.0.try_lock().is_ok(), "waiting under hide lock");
    assert!(park::ledger_is_available(), "waiting under park ledger");
    assert_eq!(
        exit.recv_timeout(Duration::from_millis(100)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout),
        "exit crossed an admitted final restoration queued behind its predecessor"
    );
    assert!(!DEACTIVATED.load(Ordering::SeqCst));
    assert!(DATA_DIR.join("komorebi.sock").exists());
    predecessor.send(()).unwrap();
    native_entered.recv_timeout(WATCHDOG).unwrap();
    assert_eq!(
        exit.recv_timeout(Duration::from_millis(100)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout),
        "native entry isn't settlement"
    );
    assert!(writes(hwnd).is_empty());
    native_release.send(()).unwrap();
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), request.exit_code());
    assert_eq!(
        writes(hwnd).into_iter().map(|(e, _)| e).collect::<Vec<_>>(),
        [effect]
    );
    assert!(DEACTIVATED.load(Ordering::SeqCst));
    assert!(!DATA_DIR.join("komorebi.sock").exists());
    assert!(placement_lane::is_pending(hwnd + 1000));
    unrelated.send(()).unwrap();
}

#[test]
fn quit_awaits_final_explorer_uncloak_not_unrelated_lane() {
    held_final_restore(
        301,
        0,
        quit::Request::Stop {
            ignore_restore: false,
        },
    );
}

#[test]
fn ctrl_c_awaits_final_unpark_not_unrelated_lane() {
    park::seed(302, 42, 77);
    held_final_restore(302, 42, quit::Request::CtrlC);
}

#[test]
fn quit_waits_for_unpark_already_admitted_by_ordinary_restore() {
    quit::reset_final_visibility_for_fixture();
    com::EXPLORER_AVAILABLE.store(false, Ordering::SeqCst);
    let hwnd = 308;
    park::seed(hwnd, 42, 77);
    let (entry, release) = hold_native(hwnd, 42);
    Window { hwnd }.restore_with_mode(false, false);
    entry.recv_timeout(WATCHDOG).unwrap();

    let (admitted, admission) = channel();
    assert!(ADMITTED.lock().unwrap().replace((hwnd, admitted)).is_none());
    let wm = Arc::new(Lock(Mutex::new(WindowManager(vec![(Window { hwnd }, false)]))));
    let exit = start_exit(wm, quit::Request::CtrlC);
    admission.recv_timeout(WATCHDOG).unwrap();
    let early = exit.recv_timeout(Duration::from_millis(100));
    release.send(()).unwrap();
    com::EXPLORER_AVAILABLE.store(true, Ordering::SeqCst);
    assert_eq!(early, Err(std::sync::mpsc::RecvTimeoutError::Timeout));
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 130);
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [42]);
}

#[test]
fn quit_awaits_final_show_not_unrelated_lane() {
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Hide;
    held_final_restore(
        303,
        4,
        quit::Request::Stop {
            ignore_restore: false,
        },
    );
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Cloak;
}

#[test]
fn ignore_restore_submits_no_visibility_or_wait_even_for_its_own_busy_hwnd() {
    let hwnd = 304;
    let release = hold_lane(hwnd);
    let wm = Arc::new(Lock(Mutex::new(WindowManager(vec![(
        Window { hwnd },
        false,
    )]))));
    let exit = start_exit(
        wm,
        quit::Request::Stop {
            ignore_restore: true,
        },
    );
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 0);
    assert!(placement_lane::is_pending(hwnd));
    release.send(()).unwrap();
    placement_lane::settled(hwnd)
        .recv_timeout(WATCHDOG)
        .unwrap();
    assert!(writes(hwnd).is_empty());
    assert!(DEACTIVATED.load(Ordering::SeqCst));
    assert!(!DATA_DIR.join("komorebi.sock").exists());
}

#[test]
fn quit_does_not_wait_for_unrelated_inline_hide_to_release_global_visibility_locks() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 305;
    let (entry, release) = hold_native(hwnd, 2);
    let caller = std::thread::spawn(move || Window { hwnd }.hide());
    entry.recv_timeout(WATCHDOG).unwrap();
    let wm = Arc::new(Lock(Mutex::new(WindowManager(vec![(
        Window { hwnd: 306 },
        false,
    )]))));
    let exit = start_exit(
        wm,
        quit::Request::Stop {
            ignore_restore: false,
        },
    );
    assert_eq!(exit.recv_timeout(Duration::from_millis(500)).unwrap(), 0);
    assert_eq!(writes(306).iter().map(|w| w.0).collect::<Vec<_>>(), [0]);
    assert!(writes(hwnd).is_empty());
    release.send(()).unwrap();
    caller.join().unwrap();
    // Subsequent ordinary hides cannot undo the final visibility turn.
    Window { hwnd: 306 }.hide();
    assert_eq!(writes(306).iter().map(|w| w.0).collect::<Vec<_>>(), [0]);
    WindowsApi::show_window(hwnd, 4);
    assert_eq!(writes(hwnd).last().unwrap().0, 4);
}

#[test]
fn slow_target_is_reported_but_normal_exit_still_requires_its_return() {
    let hwnd = 307;
    let (reported, report) = channel();
    assert!(SLOW.lock().unwrap().replace((hwnd, reported)).is_none());
    let (entry, release) = hold_native(hwnd, 0);
    let wm = Arc::new(Lock(Mutex::new(WindowManager(vec![(
        Window { hwnd },
        false,
    )]))));
    let exit = start_exit(wm, quit::Request::CtrlC);
    entry.recv_timeout(WATCHDOG).unwrap();
    report.recv_timeout(WATCHDOG).unwrap();
    assert_eq!(
        exit.recv_timeout(Duration::from_millis(100)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    );
    release.send(()).unwrap();
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 130);
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0]);
}
