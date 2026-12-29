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
    let wm = Arc::new(Lock(Mutex::new(WindowManager::new(vec![(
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
fn workspace_rollback_carries_original_owner_through_the_show_lane() {
    quit::reset_final_visibility_for_fixture();
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Hide;
    for (hwnd, replace_after_reservation, replace_after_admission_read) in
        [(920, false, false), (921, true, false), (928, false, true)]
    {
        let window = Window { hwnd };
        let owner = window.visible_workspace_owner().unwrap();
        window.hide();
        let predecessor = hold_lane(hwnd);
        if replace_after_admission_read {
            *REPLACE_AFTER_OWNER_READ.lock().unwrap() = Some(hwnd);
        }
        window.restore_for_workspace_owner(owner);
        assert!(REPLACE_AFTER_OWNER_READ.lock().unwrap().is_none());
        assert!(
            !HIDDEN_HWNDS.lock().contains(&hwnd),
            "rollback must reach admission"
        );
        assert_eq!(
            writes(hwnd).into_iter().map(|(e, _)| e).collect::<Vec<_>>(),
            [0]
        );
        if replace_after_reservation {
            *REPLACED_OWNER.lock().unwrap() = Some(hwnd);
        }
        predecessor.send(()).unwrap();
        placement_lane::settled(hwnd)
            .recv_timeout(WATCHDOG)
            .unwrap();
        *REPLACED_OWNER.lock().unwrap() = None;
        let effects = writes(hwnd).into_iter().map(|(e, _)| e).collect::<Vec<_>>();
        assert_eq!(
            effects,
            if replace_after_reservation || replace_after_admission_read {
                &[0][..]
            } else {
                &[0, 4][..]
            }
        );
    }
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Cloak;
}

#[test]
fn workspace_rollback_does_not_consume_foreign_park_or_reveal_custody() {
    quit::reset_final_visibility_for_fixture();
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Cloak;
    com::EXPLORER_AVAILABLE.store(true, Ordering::SeqCst);
    let hwnd = 922;
    let window = Window { hwnd };
    let owner = window.visible_workspace_owner().unwrap();
    park::seed(hwnd, 42, 77);
    HIDDEN_HWNDS.lock().push(hwnd);
    *REPLACED_OWNER.lock().unwrap() = Some(hwnd);
    // Refuse both an old inverse and a current owner trying to use old coordinates.
    window.restore_for_workspace_owner(owner);
    window.restore_for_workspace_owner(WindowsApi::window_thread_process_id(hwnd));
    placement_lane::settled(hwnd)
        .recv_timeout(WATCHDOG)
        .unwrap();
    *REPLACED_OWNER.lock().unwrap() = None;
    assert!(HIDDEN_HWNDS.lock().contains(&hwnd));
    assert!(
        writes(hwnd).is_empty(),
        "neither unpark nor fallback uncloak is authorized"
    );
    window.restore_for_workspace_owner(owner);
    placement_lane::settled(hwnd)
        .recv_timeout(WATCHDOG)
        .unwrap();
    assert_eq!(
        writes(hwnd).into_iter().map(|(e, _)| e).collect::<Vec<_>>(),
        [42]
    );

    let reveal = Window { hwnd: 923 };
    let reveal_owner = reveal.visible_workspace_owner().unwrap();
    reveal.hide_for_desktop(None, None);
    reveal.restore_for_workspace_owner(reveal_owner);
    placement_lane::settled(reveal.hwnd)
        .recv_timeout(WATCHDOG)
        .unwrap();
    assert!(reveal.has_desktop_visibility());
    assert_eq!(
        writes(reveal.hwnd)
            .into_iter()
            .map(|(e, _)| e)
            .collect::<Vec<_>>(),
        [0x80]
    );
    reveal.restore_for_desktop(None);
    placement_lane::settled(reveal.hwnd)
        .recv_timeout(WATCHDOG)
        .unwrap();
    assert_eq!(
        writes(reveal.hwnd)
            .into_iter()
            .map(|(e, _)| e)
            .collect::<Vec<_>>(),
        [0x80, 0x40]
    );
}

#[test]
fn park_writer_rechecks_owner_after_entering_the_placement_callback() {
    for (hwnd, replace_inside_turn) in [(924, false), (925, true)] {
        let owner = WindowsApi::window_thread_process_id(hwnd);
        let (entered, entry) = channel();
        let (resume, blocked) = channel();
        let (failed, failure) = channel();
        let run = WindowsApi::reserve_park_placement(
            hwnd,
            owner,
            false,
            false,
            move |place| {
                entered.send(()).unwrap();
                blocked.recv_timeout(WATCHDOG).unwrap();
                place(42, 77)
            },
            move || {
                failed.send(()).unwrap();
            },
        );
        run();
        entry.recv_timeout(WATCHDOG).unwrap();
        if replace_inside_turn {
            *REPLACED_OWNER.lock().unwrap() = Some(hwnd);
        }
        resume.send(()).unwrap();
        placement_lane::settled(hwnd)
            .recv_timeout(WATCHDOG)
            .unwrap();
        *REPLACED_OWNER.lock().unwrap() = None;
        assert_eq!(failure.try_recv().is_ok(), replace_inside_turn);
        assert_eq!(
            writes(hwnd).into_iter().map(|(e, _)| e).collect::<Vec<_>>(),
            if replace_inside_turn {
                &[][..]
            } else {
                &[42][..]
            }
        );
    }
}

#[test]
fn rollback_inverse_is_not_vetoed_by_the_stale_hide_foreground_guard() {
    quit::reset_final_visibility_for_fixture();
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Hide;
    let hwnd = 929;
    let app = Window { hwnd };
    let owner = app.visible_workspace_owner().unwrap();
    app.hide();
    // A native show can win before the visibility-only rollback. Keep the
    // existing foreground control on a genuinely visible native window.
    VISIBILITY.lock().unwrap().insert(hwnd, true);
    FOREGROUND.store(hwnd, Ordering::SeqCst);
    assert_eq!(
        WindowsApi::live_repair_foreground(),
        desktop_reveal::RepairForeground::Present((hwnd, owner))
    );
    app.restore_for_workspace_owner(owner);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    FOREGROUND.store(0, Ordering::SeqCst);
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Cloak;
    assert_eq!(writes(hwnd).into_iter().map(|(effect, _)| effect).collect::<Vec<_>>(), [0, 4]);
}

#[test]
fn workspace_uncloak_rechecks_owner_after_explorer_view_lookup() {
    quit::reset_final_visibility_for_fixture();
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Cloak;
    com::EXPLORER_AVAILABLE.store(true, Ordering::SeqCst);
    for (hwnd, replace_during_lookup) in [(926, false), (927, true)] {
        let window = Window { hwnd };
        let owner = window.visible_workspace_owner().unwrap();
        window.hide();
        let (lookup, release) = hold_native(hwnd, com::LOOKUP);
        let caller = std::thread::spawn(move || window.restore_for_workspace_owner(owner));
        lookup.recv_timeout(WATCHDOG).unwrap();
        if replace_during_lookup {
            *REPLACED_OWNER.lock().unwrap() = Some(hwnd);
        }
        release.send(()).unwrap();
        caller.join().unwrap();
        placement_lane::settled(hwnd)
            .recv_timeout(WATCHDOG)
            .unwrap();
        *REPLACED_OWNER.lock().unwrap() = None;
        assert_eq!(
            writes(hwnd).into_iter().map(|(e, _)| e).collect::<Vec<_>>(),
            if replace_during_lookup {
                &[2][..]
            } else {
                &[2, 0][..]
            }
        );
    }
}

#[test]
fn main_exit_waits_for_launcher_creation_after_releasing_the_wm_lock() {
    let wm = Arc::new(Lock(Mutex::new(WindowManager::default())));
    let (entered, entry) = channel();
    let (resume, hold) = channel();
    assert!(LAUNCH_DRAIN.lock().replace((entered, hold)).is_none());
    let exit = start_exit(wm.clone(), quit::Request::CtrlC);
    entry.recv_timeout(WATCHDOG).unwrap();
    assert!(wm.0.try_lock().is_ok());
    let early = exit.try_recv();
    resume.send(()).unwrap();
    assert_eq!(early, Err(std::sync::mpsc::TryRecvError::Empty));
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 130);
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
fn quit_waits_for_desktop_show_already_admitted() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 309;
    let app = Window { hwnd };
    app.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80]);

    let (entry, release) = hold_native(hwnd, 0x40);
    app.restore_for_desktop(None);
    entry.recv_timeout(WATCHDOG).unwrap();
    let (admitted, admission) = channel();
    assert!(ADMITTED.lock().unwrap().replace((hwnd, admitted)).is_none());
    // Treat this as a monocle member: normally skipped by ordinary quit restore.
    let wm = Arc::new(Lock(Mutex::new(WindowManager::new(vec![(app, true)]))));
    let exit = start_exit(wm, quit::Request::CtrlC);
    admission.recv_timeout(WATCHDOG).unwrap();
    let early = exit.recv_timeout(Duration::from_millis(100));
    release.send(()).unwrap();
    assert_eq!(early, Err(std::sync::mpsc::RecvTimeoutError::Timeout));
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 130);
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80, 0x40, 0x40]);
    assert!(!app.has_desktop_visibility());
}

#[test]
fn quit_restores_a_desktop_hidden_window_outside_current_membership() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 310;
    let app = Window { hwnd };
    app.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(app.has_desktop_visibility());
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80]);

    // Membership can disappear before the visibility inverse (for example,
    // during monitor reconciliation). Quit still owns this exact hide.
    let (entry, release) = hold_native(hwnd, 0x40);
    let wm = Arc::new(Lock(Mutex::new(WindowManager::default())));
    let exit = start_exit(wm.clone(), quit::Request::CtrlC);
    let entered = entry.recv_timeout(Duration::from_millis(250));
    if entered.is_err() {
        let _ = HELD_NATIVE.lock().unwrap().take();
        assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 130);
        panic!("quit exited without attempting the owned desktop show");
    }
    let lock_available = wm.0.try_lock().is_ok();
    let early = exit.recv_timeout(Duration::from_millis(100));
    release.send(()).unwrap();
    assert!(lock_available, "waiting under WM lock");
    assert_eq!(early, Err(std::sync::mpsc::RecvTimeoutError::Timeout));
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 130);
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80, 0x40]);
    assert!(!app.has_desktop_visibility());
}

#[test]
fn reveal_hide_cannot_adopt_replacement_at_reservation() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 321;
    script_owners(hwnd, &[(1, 1), (2, 2)]);
    Window { hwnd }.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(writes(hwnd).is_empty(), "reveal hid the replacement owner");
}

#[test]
fn orphan_quit_restore_cannot_adopt_replacement_at_reservation() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 322;
    Window { hwnd }.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    script_owners(hwnd, &[(1, 1), (2, 2)]);
    let wm = Arc::new(Lock(Mutex::new(WindowManager::default())));
    let exit = start_exit(wm, quit::Request::CtrlC);
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 130);
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80], "quit showed the replacement owner");
}

#[test]
fn quit_refuses_to_exit_after_same_owner_desktop_show_failure() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 323;
    let app = Window { hwnd };
    app.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    *FAIL_WRITE.lock().unwrap() = Some((hwnd, 0x40));
    let wm = Arc::new(Lock(Mutex::new(WindowManager::default())));
    let before = LAUNCH_DRAIN_CALLS.load(Ordering::SeqCst);
    let refused = start_exit(wm.clone(), quit::Request::CtrlC);
    assert_eq!(refused.recv_timeout(WATCHDOG).unwrap(), -1, "failed native show was reported as a completed exit");
    assert_eq!(LAUNCH_DRAIN_CALLS.load(Ordering::SeqCst), before, "failed quit must not permanently close launcher admission");
    assert!(app.has_desktop_visibility());
    assert!(!DEACTIVATED.load(Ordering::SeqCst));
    let retry = start_exit(wm, quit::Request::CtrlC);
    assert_eq!(retry.recv_timeout(WATCHDOG).unwrap(), 130);
    assert_eq!(LAUNCH_DRAIN_CALLS.load(Ordering::SeqCst), before + 1);
    assert!(!app.has_desktop_visibility());
}

#[test]
fn rejected_provisional_quit_keeps_ownership_until_a_successful_restore() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 1324;
    let app = Window { hwnd };
    app.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    *FAIL_WRITE.lock().unwrap() = Some((hwnd, 0x40));
    let wm = Arc::new(Lock(Mutex::new(WindowManager::default())));
    let provisional = quit::Request::EarlyShellCancelled;
    quit::request(provisional);
    let refused = start_exit(wm.clone(), quit::wait());
    assert_eq!(refused.recv_timeout(WATCHDOG).unwrap(), -1);
    assert!(quit::requested(), "a refused restore lost the provisional cancellation");
    assert!(app.has_desktop_visibility());
    // Neither a fresh parent command nor a forced kill should be necessary.
    let retry = start_exit(wm, quit::wait());
    assert_eq!(retry.recv_timeout(WATCHDOG).unwrap(), 0);
    assert!(!app.has_desktop_visibility());
}

#[test]
fn parent_loss_during_a_refused_ordinary_stop_is_not_discarded() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 1325;
    let app = Window { hwnd };
    app.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    *FAIL_WRITE.lock().unwrap() = Some((hwnd, 0x40));
    let wm = Arc::new(Lock(Mutex::new(WindowManager::default())));
    let stop = quit::Request::Stop { ignore_restore: false };
    quit::request(stop);
    assert_eq!(quit::wait(), stop);
    let (entered, release) = hold_native(hwnd, 0x40);
    let refused = start_exit(wm.clone(), stop);
    entered.recv_timeout(WATCHDOG).unwrap();
    quit::request(quit::Request::EarlyShellCancelled);
    release.send(()).unwrap();
    assert_eq!(refused.recv_timeout(WATCHDOG).unwrap(), -1);
    assert!(quit::requested(), "the occupied ordinary quit latch discarded parent loss");
    assert!(app.has_desktop_visibility());
    assert_eq!(quit::wait(), quit::Request::EarlyShellCancelled);
    let retry = start_exit(wm, quit::Request::EarlyShellCancelled);
    assert_eq!(retry.recv_timeout(WATCHDOG).unwrap(), 0);
    assert!(!app.has_desktop_visibility());
}

#[test]
fn quit_native_success_without_show_readback_is_not_restoration() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 325;
    let app = Window { hwnd };
    app.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(!WindowsApi::is_window_visible(hwnd));
    *MISS_EFFECT.lock().unwrap() = Some(hwnd);
    let wm = Arc::new(Lock(Mutex::new(WindowManager::default())));
    assert_eq!(start_exit(wm.clone(), quit::Request::CtrlC).recv_timeout(WATCHDOG).unwrap(), -1);
    assert!(!WindowsApi::is_window_visible(hwnd));
    assert!(app.has_desktop_visibility());
    assert_eq!(start_exit(wm, quit::Request::CtrlC).recv_timeout(WATCHDOG).unwrap(), 130);
    assert!(WindowsApi::is_window_visible(hwnd));
}

#[test]
fn quit_retired_desktop_owner_is_not_treated_as_failed_show() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 324;
    let app = Window { hwnd };
    app.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    script_owners(hwnd, &[(1, 1), (0, 0)]);
    let wm = Arc::new(Lock(Mutex::new(WindowManager::default())));
    let exit = start_exit(wm, quit::Request::CtrlC);
    assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), 130);
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80]);
    assert!(OUTCOMES.lock().unwrap().iter().any(|&(h, msg)| h == hwnd && msg.contains("owner retired")));
    assert!(!DESKTOP_HIDDEN.lock().contains_key(&hwnd));
}

#[test]
fn reveal_lanes_do_not_overlap_foreground_turns_and_leave_unrelated_lane_live() {
    quit::reset_final_visibility_for_fixture();
    use desktop_settlement::{begin, defer_press, take_settled};
    let visit = std::num::NonZeroU64::new(341).unwrap();
    let (wake, receipt) = channel();
    let mut turns = begin(visit, 2, move |id| { wake.send(id).unwrap(); }).into_iter();
    FOREGROUND.store(341, Ordering::SeqCst);
    desktop_foreground::start(visit, Some(341));
    let (a_in, a_release) = hold_native(341, 0x80);
    Window { hwnd: 341 }.hide_for_desktop(Some(visit), turns.next());
    a_in.recv_timeout(WATCHDOG).unwrap();
    assert_eq!(FOREGROUND.load(Ordering::SeqCst), 342);
    let (b_in, b_release) = hold_native(342, 0x80);
    Window { hwnd: 342 }.hide_for_desktop(Some(visit), turns.next());
    assert_eq!(defer_press(700), Ok(true));
    assert!(placement_lane::is_pending(342));
    assert_eq!(placement_lane::wait(343, || 17), 17);
    let before = b_in.recv_timeout(Duration::from_millis(150));
    if before.is_ok() {
        b_release.send(()).unwrap();
        a_release.send(()).unwrap();
        panic!("peer native hide entered before first attribution finished");
    }
    assert_eq!(before, Err(std::sync::mpsc::RecvTimeoutError::Timeout));
    assert!(receipt.try_recv().is_err(), "admission was misreported as native settlement");
    a_release.send(()).unwrap();
    b_in.recv_timeout(WATCHDOG).unwrap();
    b_release.send(()).unwrap();
    assert_eq!(receipt.recv_timeout(WATCHDOG).unwrap(), visit);
    assert_eq!(take_settled(visit), Some((desktop_settlement::Phase::Hide, false, vec![700])));
    assert_eq!(desktop_foreground::accepts(visit, Some(343)), Some(true));
    assert_eq!(writes(341).len(), 1);
    assert_eq!(writes(342).len(), 1);
    Window { hwnd: 341 }.restore_for_desktop(None);
    Window { hwnd: 342 }.restore_for_desktop(None);
    placement_lane::settled(341).recv_timeout(WATCHDOG).unwrap();
    placement_lane::settled(342).recv_timeout(WATCHDOG).unwrap();
    desktop_foreground::retire(visit);
    FOREGROUND.store(0, Ordering::SeqCst);
}

#[test]
fn failed_initial_hide_reports_failure_and_retains_possible_inverse() {
    quit::reset_final_visibility_for_fixture();
    let hwnd = 344;
    *FAIL_WRITE.lock().unwrap() = Some((hwnd, 0x80));
    let visit = std::num::NonZeroU64::new(hwnd as u64).unwrap();
    let (wake, receipt) = channel();
    let mut turns = desktop_settlement::begin(visit, 1, move |id| { wake.send(id).unwrap(); });
    let app = Window { hwnd };
    app.hide_for_desktop(Some(visit), turns.pop());
    assert_eq!(receipt.recv_timeout(WATCHDOG).unwrap(), visit);
    assert_eq!(desktop_settlement::take_settled(visit), Some((desktop_settlement::Phase::Hide, true, vec![])));
    assert!(app.has_desktop_visibility());
    app.restore_for_desktop(None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(!app.has_desktop_visibility());
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80, 0x40]);
}

#[test]
fn stale_show_repair_executes_after_the_earlier_restore_in_the_same_hwnd_lane() {
    quit::reset_final_visibility_for_fixture();
    com::EXPLORER_AVAILABLE.store(true, Ordering::SeqCst);
    let hwnd = 351;
    let app = Window { hwnd };
    app.hide_for_desktop(None, None);
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    let release = hold_lane(hwnd);
    app.restore_for_desktop(None);
    app.hide_stale_show((1, 1));
    release.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80, 0x40, 2]);
    app.restore();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80, 0x40, 2, 0]);
}

#[test]
fn late_repair_cannot_adopt_a_replacement_or_use_hidden_foreground_as_authority() {
    quit::reset_final_visibility_for_fixture();
    com::EXPLORER_AVAILABLE.store(true, Ordering::SeqCst);
    let hwnd = 352;
    let app = Window { hwnd };
    let release = hold_lane(hwnd);
    app.hide_stale_show((1, 1));
    script_owners(hwnd, &[(2, 2)]);
    release.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(writes(hwnd).is_empty());
    let other = 353;
    // GetForegroundWindow may still return an HWND that already went hidden.
    VISIBILITY.lock().unwrap().insert(other, false);
    FOREGROUND.store(other, Ordering::SeqCst);
    Window { hwnd: other }.hide_stale_show((1, 1));
    placement_lane::settled(other).recv_timeout(WATCHDOG).unwrap();
    assert_eq!(writes(other).iter().map(|w| w.0).collect::<Vec<_>>(), [2]);
    FOREGROUND.store(0, Ordering::SeqCst);
}

#[test]
fn genuine_native_foreground_can_protect_an_admitted_but_waiting_repair() {
    quit::reset_final_visibility_for_fixture();
    com::EXPLORER_AVAILABLE.store(true, Ordering::SeqCst);
    let hwnd = 354;
    let app = Window { hwnd };
    let release = hold_lane(hwnd);
    app.hide_stale_show((1, 1));
    assert!(placement_lane::is_pending(hwnd));
    FOREGROUND.store(hwnd, Ordering::SeqCst);
    let receipt = desktop_reveal::observe_native_foreground(hwnd, (1, 1), 1, 1);
    release.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(writes(hwnd).is_empty(), "an older presentation repair interrupted current native activation");
    desktop_reveal::retire_native_foreground(receipt);
    app.hide_stale_show((1, 1));
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(writes(hwnd).is_empty(), "retiring a receipt must not remove protection from actual foreground");
    FOREGROUND.store(0, Ordering::SeqCst);
    assert_eq!(desktop_reveal::take_unprotected_repairs(WindowsApi::live_repair_foreground), [(hwnd, (1, 1))]);
    app.hide_stale_show((1, 1));
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [2]);
}

#[test]
fn accepted_activation_retires_older_repair_beyond_the_foreground_event_scope() {
    quit::reset_final_visibility_for_fixture();
    com::EXPLORER_AVAILABLE.store(true, Ordering::SeqCst);
    let hwnd = 355;
    let app = Window { hwnd };
    let release = hold_lane(hwnd);
    app.hide_stale_show((1, 1));
    assert!(placement_lane::is_pending(hwnd));
    FOREGROUND.store(hwnd, Ordering::SeqCst);
    let receipt = desktop_reveal::observe_native_foreground(hwnd, (1, 1), 1, 1);
    assert!(desktop_reveal::native_foreground_fresh(receipt, hwnd, (1, 1)));
    assert!(!desktop_reveal::native_foreground_fresh(receipt, hwnd, (2, 2)));
    desktop_reveal::cancel_stale_repairs(hwnd, (1, 1));
    desktop_reveal::retire_native_foreground(receipt);
    // Lose foreground before the queued turn: only the canceled ticket
    // should protect against an obsolete write now.
    FOREGROUND.store(0, Ordering::SeqCst);
    release.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(writes(hwnd).is_empty(), "the stale repair survived its explicit activation supersession");
    app.hide_stale_show((1, 1));
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [2]);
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
    let wm = Arc::new(Lock(Mutex::new(WindowManager::new(vec![(Window { hwnd }, false)]))));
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
    let wm = Arc::new(Lock(Mutex::new(WindowManager::new(vec![(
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
    let wm = Arc::new(Lock(Mutex::new(WindowManager::new(vec![(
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
    let wm = Arc::new(Lock(Mutex::new(WindowManager::new(vec![(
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
#[test]
fn partial_desktop_quit_rehides_success_before_reopening_ingress() {
    quit::reset_final_visibility_for_fixture();
    let (a, b) = (930, 931);
    for hwnd in [a, b, 934] {
        Window { hwnd }.hide_for_desktop(None, None);
        placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    }
    *FAIL_WRITE.lock().unwrap() = Some((b, 0x40));
    let wm = Arc::new(Lock(Mutex::new(WindowManager::new(vec![
        (Window { hwnd: a }, false), (Window { hwnd: b }, false),
        (Window { hwnd: 934 }, false), (Window { hwnd: 935 }, false),
    ]))));
    let (entry, released) = hold_native(a, 0x80);
    let request = quit::Request::Stop { ignore_restore: false };
    quit::request(request);
    let result = start_exit(wm.clone(), request);
    if entry.recv_timeout(Duration::from_millis(350)).is_err() {
        panic!("partial quit did not reserve a rollback for the exposed inactive window");
    }
    assert!(wm.0.try_lock().is_ok(), "rollback waited under WM lock");
    assert!(HIDDEN_HWNDS.0.try_lock().is_ok(), "rollback waited under hide lock");
    assert!(quit::requested(), "ingress reopened before rollback settled");
    assert!(WindowsApi::is_window_visible(a));
    released.send(()).unwrap();
    assert_eq!(result.recv_timeout(WATCHDOG).unwrap(), -1);
    assert!(!WindowsApi::is_window_visible(a));
    assert!(Window { hwnd: a }.has_desktop_visibility());
    assert!(Window { hwnd: b }.has_desktop_visibility());
    assert!(WindowsApi::is_window_visible(934) && !Window { hwnd: 934 }.has_desktop_visibility());
    assert_eq!(writes(934).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80, 0x40]);
    assert!(writes(935).is_empty(), "declined desktop phase restored unrelated ordinary presentation");
    assert!(!quit::requested());
    quit::request(request);
    assert_eq!(start_exit(wm, request).recv_timeout(WATCHDOG).unwrap(), 0);
    assert!(WindowsApi::is_window_visible(a) && WindowsApi::is_window_visible(b));
    assert_eq!(writes(a).iter().map(|w| w.0).collect::<Vec<_>>(), [0x80, 0x40, 0x80, 0x40]);
}

#[test]
fn vetoed_stale_hide_has_no_applied_marker_and_preserves_newer_hide() {
    quit::reset_final_visibility_for_fixture();
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Hide;
    let hwnd = 932;
    let app = Window { hwnd };
    let release = hold_lane(hwnd);
    app.hide_stale_show((1, 1));
    let marked_at_admission = HIDDEN_HWNDS.lock().contains(&hwnd);
    FOREGROUND.store(hwnd, Ordering::SeqCst);
    release.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(!marked_at_admission, "stale hide published an applied marker at admission");
    assert!(writes(hwnd).is_empty());
    assert!(!HIDDEN_HWNDS.lock().contains(&hwnd));
    assert!(WindowsApi::is_window_visible(hwnd));
    let release = hold_lane(hwnd);
    app.hide_stale_show((1, 1));
    app.hide_with_mode(true, false);
    release.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    FOREGROUND.store(0, Ordering::SeqCst);
    assert!(HIDDEN_HWNDS.lock().contains(&hwnd), "veto cleared a newer hide");
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0]);
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Cloak;
}
#[test]
fn explicit_detach_releases_exact_inverse_and_refuses_replaced_owner_at_native_entry() {
    quit::reset_final_visibility_for_fixture();
    for (hwnd, replace) in [(936, false), (937, true)] {
        let app = Window { hwnd };
        app.hide_for_desktop(None, None);
        placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
        let hold = hold_lane(hwnd);
        app.release_desktop_unmanaged((1, 1));
        assert!(app.has_desktop_visibility());
        if replace { *REPLACED_OWNER.lock().unwrap() = Some(hwnd); }
        hold.send(()).unwrap();
        placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
        *REPLACED_OWNER.lock().unwrap() = None;
        assert!(!app.has_desktop_visibility());
        let effects = writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>();
        assert_eq!(effects, if replace { &[0x80][..] } else { &[0x80, 0x40][..] });
    }
}

#[test]
fn stale_hide_marks_real_native_effects_and_rejects_a_failed_write() {
    quit::reset_final_visibility_for_fixture();
    com::EXPLORER_AVAILABLE.store(true, Ordering::SeqCst);
    for (hwnd, backend, effect, applied) in [
        (938, HidingBehaviour::Hide, 0, true), (939, HidingBehaviour::Minimize, 6, true),
        (940, HidingBehaviour::Cloak, 2, true), (941, HidingBehaviour::Hide, 0, false),
    ] {
        *HIDING_BEHAVIOUR.lock() = backend;
        if !applied { *MISS_ORDINARY_HIDE.lock().unwrap() = Some(hwnd); }
        let app = Window { hwnd };
        let hold = hold_lane(hwnd);
        app.hide_stale_show((1, 1));
        let marked_on_admission = HIDDEN_HWNDS.lock().contains(&hwnd);
        hold.send(()).unwrap();
        placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
        assert!(!marked_on_admission);
        assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [effect]);
        assert_eq!(HIDDEN_HWNDS.lock().contains(&hwnd), applied);
    }
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Cloak;
    *ICONIC.lock().unwrap() = None;
    *CLOAKED.lock().unwrap() = None;
    *MISS_ORDINARY_HIDE.lock().unwrap() = None;
}
#[test]
fn failed_entered_stale_hide_cannot_remove_newer_ordinary_marker() {
    quit::reset_final_visibility_for_fixture();
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Hide;
    let hwnd = 942;
    let app = Window { hwnd };
    *MISS_ORDINARY_HIDE.lock().unwrap() = Some(hwnd);
    let (first, release_first) = hold_native(hwnd, 0);
    app.hide_stale_show((1, 1));
    first.recv_timeout(WATCHDOG).unwrap();
    let (second, release_second) = hold_native(hwnd, 0);
    app.hide_with_mode(true, false);
    release_first.send(()).unwrap();
    second.recv_timeout(WATCHDOG).unwrap();
    // The first call returned with visibility unchanged. The second call is
    // now entered, and the failed first disposition must not erase its marker.
    let newer_marker = HIDDEN_HWNDS.lock().contains(&hwnd);
    let still_visible = WindowsApi::is_window_visible(hwnd);
    release_second.send(()).unwrap();
    placement_lane::settled(hwnd).recv_timeout(WATCHDOG).unwrap();
    assert!(newer_marker && still_visible);
    assert!(!WindowsApi::is_window_visible(hwnd));
    assert_eq!(writes(hwnd).iter().map(|w| w.0).collect::<Vec<_>>(), [0, 0]);
    *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Cloak;
}

// Compose the real refusal/visibility path with the existing native-event
// consumer and retirement admission. Route/native focus policy is independently
// exercised by reservation-host.py --retirement.
#[cfg(composed_retirement)]
mod composed_retirement {
    use super::*;
    use super::Lock as Mutex;
    use std::sync::OnceLock;

    #[derive(Clone, Copy)]
    struct Lease { temporary: u64 }
    struct OwnedHandle(Sender<()>);
    impl Drop for OwnedHandle {
        fn drop(&mut self) { let _ = self.0.send(()); }
    }
    struct Running { lease: Lease }
    static ACTIVE: Lock<Vec<Running>> = Lock(std::sync::Mutex::new(Vec::new()));
    static WAKE_OBSERVER: Lock<Option<Sender<(bool, bool)>>> = Lock(std::sync::Mutex::new(None));
    static FOCUS_WRITES: Lock<Vec<usize>> = Lock(std::sync::Mutex::new(Vec::new()));
    const REHIDE: isize = 941;
    const FAIL_SHOW: isize = 942;

    /* COMPOSED_MESSAGE */
    /* COMPOSED_WAKE */
    /* COMPOSED_LISTENER */
    /* COMPOSED_RETIREMENT */

    pub(crate) fn wake_retirements() {
        if let Some(send) = WAKE_OBSERVER.lock().as_ref() {
            send.send((quit::requested(), WindowsApi::is_window_visible(REHIDE))).unwrap();
        }
        publish_retirement_wake();
    }

    fn retirement_destination(_: &WindowManager, message: &Retirement) -> Option<usize> {
        assert_eq!(message.lease.temporary, 8001);
        assert_eq!(&*message.device, "test-display");
        assert_eq!(message.owned.as_ref().map(|(pid, _)| *pid), Some(29));
        assert!(!quit::requested());
        assert!(!WindowsApi::is_window_visible(REHIDE));
        Some(7)
    }
    fn cleanup(_: &mut WindowManager, _: Lease, _: &str) {}
    impl WindowManager {
        fn focus_workspace(&mut self, origin: usize) -> Result<()> {
            FOCUS_WRITES.lock().push(origin);
            Ok(())
        }
    }

    struct WindowManagerEvent(Sender<()>);
    #[derive(Default)]
    pub(super) struct NativeOnly(Option<Sender<()>>);
    impl NativeOnly {
        fn next(&mut self, receiver: &crossbeam_channel::Receiver<WindowManagerEvent>)
            -> std::result::Result<WindowManagerEvent, crossbeam_channel::TryRecvError>
        {
            let event = receiver.try_recv();
            if matches!(event, Err(crossbeam_channel::TryRecvError::Empty)) && let Some(ready) = self.0.take() {
                ready.send(()).unwrap();
            }
            event
        }
    }
    fn dispatch_event(_: &mut WindowManager, event: WindowManagerEvent) {
        event.0.send(()).unwrap();
    }

    #[test]
    fn refused_quit_wakes_exact_retirement_only_after_compensating_visibility() {
        quit::reset_final_visibility_for_fixture();
        *HIDING_BEHAVIOUR.lock() = HidingBehaviour::Hide;
        let rehide = Window::from(REHIDE);
        let failed = Window::from(FAIL_SHOW);
        for window in [rehide, failed] {
            window.hide_for_desktop(None, None);
            placement_lane::settled(window.hwnd).recv_timeout(WATCHDOG).unwrap();
            assert!(!WindowsApi::is_window_visible(window.hwnd));
        }
        *FAIL_WRITE.lock().unwrap() = Some((FAIL_SHOW, SWP_SHOWWINDOW as i32));
        let (entered_rehide, release_rehide) = hold_native(REHIDE, 0x80);
        let (wake_observer, wake_seen) = channel();
        assert!(WAKE_OBSERVER.lock().replace(wake_observer).is_none());

        let (started, idle) = channel();
        let mut model = WindowManager::new(vec![(rehide, false)]);
        model.follow_ups = NativeOnly(Some(started));
        let wm = Arc::new(Lock(std::sync::Mutex::new(model)));
        let (native, incoming) = crossbeam_channel::unbounded();
        let (send, retirements) = crossbeam_channel::bounded(0);
        let reopened = retirement_wake_receiver();
        let consumer = {
            let wm = Arc::clone(&wm);
            std::thread::spawn(move || run_event_loop(&wm, incoming, retirements, reopened))
        };
        // The consumer takes the WM lock before selecting its first retirement.
        idle.recv_timeout(WATCHDOG).expect("listener checked the native queue");
        let (retired, receipt) = channel();
        let lease = Lease { temporary: 8001 };
        ACTIVE.lock().push(Running { lease });
        let handle = Arc::new(OwnedHandle(retired));
        let exact = Arc::downgrade(&handle);
        let request = quit::Request::CtrlC;
        {
            let _guard = wm.lock();
            send.send_timeout(Retirement { lease, device: "test-display".into(), owned: Some((29, handle)) }, WATCHDOG)
                .ok().expect("retirement was dequeued while the WM lock was held");
            quit::request(request);
        }
        let (event_processed, barrier) = channel();
        native.send(WindowManagerEvent(event_processed)).ok().unwrap();
        barrier.recv_timeout(WATCHDOG).unwrap();
        let exit = start_exit(Arc::clone(&wm), request);
        entered_rehide.recv_timeout(WATCHDOG).expect("real compensation entered native hide");
        let while_held = (quit::requested(), WindowsApi::is_window_visible(REHIDE), exact.strong_count(),
                          wake_seen.try_recv(), receipt.try_recv(), ACTIVE.lock().len());
        release_rehide.send(()).unwrap();

        assert_eq!(while_held, (true, true, 1, Err(std::sync::mpsc::TryRecvError::Empty),
                               Err(std::sync::mpsc::TryRecvError::Empty), 1),
                   "compensating visibility must fence ingress, wake and exact retirement custody");
        assert_eq!(exit.recv_timeout(WATCHDOG).unwrap(), -1);
        assert_eq!(wake_seen.recv_timeout(WATCHDOG).expect("refusal must signal launcher retirement"), (false, false));
        receipt.recv_timeout(WATCHDOG).expect("the retained exact handle must retire even without new events");
        assert!(exact.upgrade().is_none());
        assert!(ACTIVE.lock().is_empty());
        assert_eq!(*FOCUS_WRITES.lock(), [7]);
        assert!(wake_seen.try_recv().is_err());
        WAKE_OBSERVER.lock().take();
        drop(native);
        consumer.join().unwrap();
    }
}
