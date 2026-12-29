// Consumed by reservation-host.py --retirement. The listener's Crossbeam
// selection, launcher retirement, native focus sampling and quit state are real.
#[cfg(retirement_probe)]
mod retirement {
    use super::{ACTIVE, EPOCH, FOCUS_EFFECTS, FOREGROUND, ProcessCustody, Retirement, Running, WindowManager, prod, quit, schedule};
    use crossbeam_channel::{Receiver, Sender};
    use std::{sync::{Arc, OnceLock, mpsc}, time::Duration};
    use crate::hypr::launch_workspace::{self, Retirement as QueuedRetirement};

    const WAIT: Duration = Duration::from_secs(2);

    struct Mutex<T>(std::sync::Mutex<T>);
    impl<T> Mutex<T> {
        fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
    }

    enum WindowManagerEvent {
        Sample { foreground: isize, navigation: u64 },
        Barrier(Sender<(usize, usize, usize, Vec<isize>)>, mpsc::Sender<()>),
    }

    fn dispatch_event(wm: &mut WindowManager, event: WindowManagerEvent) {
        match event {
            WindowManagerEvent::Sample { foreground, navigation } => {
                FOREGROUND.set(foreground);
                EPOCH.set(navigation);
            }
            WindowManagerEvent::Barrier(done, drained) => {
                assert!(wm.follow_ups.after_drain.replace(drained).is_none());
                let selected = &wm.monitors()[1];
                let effects = FOCUS_EFFECTS.with_borrow(|items| items.clone());
                done.send((wm.focused_monitor_idx(), selected.focused_workspace_idx(), selected.workspaces().len(), effects)).unwrap();
            }
        }
    }

    ACTUAL_LISTENER
    RESUME_WAKE
    fn reopen() {
        REOPEN_AFTER_REFUSAL
    }

    fn snapshot(sender: &Sender<WindowManagerEvent>) -> (usize, usize, usize, Vec<isize>) {
        let (send, recv) = crossbeam_channel::bounded(1);
        // Wait for the listener's next empty read, not just dispatch. Taking the
        // WM lock before that read would block the retirement rendezvous.
        let (drained, idle) = mpsc::channel();
        sender.send(WindowManagerEvent::Barrier(send, drained)).unwrap();
        idle.recv_timeout(WAIT).unwrap();
        recv.recv_timeout(WAIT).unwrap()
    }

    #[test]
    fn dequeued_retirement_survives_refused_quit_and_revalidates_fresh_native_input() {
        for (foreground, navigation_changed, restore) in [(29, false, true), (17, false, false), (29, true, false)] {
            let mut model = schedule::setup();
            let lease = prod::try_reserve(&mut model, 1).unwrap();
            ACTIVE.lock().clear();
            ACTIVE.lock().push(Running { lease });
            let wm = Arc::new(Mutex(std::sync::Mutex::new(model)));
            let (native, incoming) = crossbeam_channel::unbounded();
            // The rendezvous proves the sole consumer already dequeued the
            // retirement before this test requests quit under the held WM lock.
            let (send, retirements) = crossbeam_channel::bounded::<QueuedRetirement>(0);
            let reopened = retirement_wake_receiver();
            let consumer = {
                let wm = Arc::clone(&wm);
                std::thread::spawn(move || run_event_loop(&wm, incoming, retirements, reopened))
            };
            // Before the quit, opposite samples are installed on the actual
            // consumer thread. After reopening, use only the fresh native turn.
            native.send(WindowManagerEvent::Sample {
                foreground: if restore { 17 } else { 29 }, navigation: lease.navigation,
            }).unwrap();
            assert_eq!(snapshot(&native), (1, 1, 2, vec![]));

            let (finished, retirement_dropped) = mpsc::channel();
            {
                let _guard = wm.lock();
                send.send_timeout(Retirement {
                    lease, device: "2".into(), owned: Some((121, Arc::new(ProcessCustody(finished)))),
                }, WAIT).ok().expect("listener received the exact retirement");
                quit::request(quit::Request::CtrlC);
            }
            // The listener must still service its native receiver and cannot
            // drop the only exact handle, navigate, or retire ACTIVE yet.
            assert_eq!(snapshot(&native), (1, 1, 2, vec![]));
            assert_eq!(ACTIVE.lock().len(), 1);
            assert!(matches!(retirement_dropped.try_recv(), Err(mpsc::TryRecvError::Empty)),
                "dequeued retirement lost its exact process custody during reversible quit");

            {
                let _guard = wm.lock();
                native.send(WindowManagerEvent::Sample {
                    foreground, navigation: lease.navigation + u64::from(navigation_changed),
                }).unwrap();
                // Production refusal branch signals once; no new retirement,
                // retry of the user quit action, or timer tick is supplied.
                reopen();
            }
            retirement_dropped.recv_timeout(WAIT).expect("quit refusal woke the retained retirement");
            assert!(ACTIVE.lock().is_empty());
            let expected = if restore { (1, 0, 1, vec![21]) } else { (1, 1, 2, vec![]) };
            assert_eq!(snapshot(&native), expected, "replay must use the route and foreground of the prioritized native turn");
            drop(native);
            consumer.join().unwrap();
        }
    }
}
