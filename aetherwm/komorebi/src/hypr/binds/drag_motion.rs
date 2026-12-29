use std::sync::{Condvar, Mutex};

use crate::modifier_drag_route::{ModifierRelease, Point};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct DragMotion {
    pub(super) hwnd: isize,
    pub(super) owner: (u32, u32),
    pub(super) start: Point,
    pub(super) geometry: DragGeometry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DragGeometry {
    Move { outer_origin: Point },
    Resize { origin: Point, size: Point, edges: (i8, i8) },
}

impl DragMotion {
    pub(super) fn delta_at(self, (x, y): Point) -> Point {
        (x - self.start.0, y - self.start.1)
    }
}

#[derive(Debug)]
enum State {
    Idle,
    Held(DragMotion, Preview),
    Released(DragMotion, ModifierRelease, Preview),
    Finishing(DragMotion),
}

#[derive(Clone, Copy, Debug)]
enum Preview {
    Empty,
    Pending(Point),
    SettledResize(Result<Placed, ()>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Placed {
    Move,
    Resize(Point),
}

/// Single producer (the hook), single consumer (the corresponding drag worker). Only the worker
/// may call Win32, and it never does so with the mailbox locked.
pub(super) struct DragMailbox {
    state: Mutex<State>,
    wake: Condvar,
}

impl DragMailbox {
    pub(super) const fn new() -> Self {
        Self {
            state: Mutex::new(State::Idle),
            wake: Condvar::new(),
        }
    }

    pub(super) fn begin(&self, drag: DragMotion) -> bool {
        let mut state = self.state.lock().unwrap();
        if !matches!(*state, State::Idle) {
            return false;
        }
        *state = State::Held(drag, Preview::Empty);
        true
    }

    pub(super) fn owns(&self, hwnd: isize) -> bool {
        match *self.state.lock().unwrap() {
            State::Idle => false,
            State::Held(drag, _) | State::Released(drag, _, _) | State::Finishing(drag) => {
                drag.hwnd == hwnd
            }
        }
    }

    pub(super) fn preview(&self, point: Point) {
        if let State::Held(_, preview) = &mut *self.state.lock().unwrap()
            && !matches!(
                std::mem::replace(preview, Preview::Pending(point)),
                Preview::Pending(_)
            )
        {
            self.wake.notify_one();
        }
    }

    pub(super) fn release(&self, release: ModifierRelease) {
        let mut state = self.state.lock().unwrap();
        if let State::Held(drag, preview) = *state {
            // Move uses the exact up point. Resize keeps its last sampled geometry, not
            // a synthetic mouse-up resize. Rejecting the route discards queued work for both.
            let position = if release.has_target() {
                match drag.geometry {
                    DragGeometry::Move { .. } => Preview::Pending(release.point),
                    DragGeometry::Resize { .. } => preview,
                }
            } else {
                Preview::Empty
            };
            *state = State::Released(drag, release, position);
            self.wake.notify_one();
        }
    }

    pub(super) fn complete(&self, hwnd: isize, owner: (u32, u32)) -> bool {
        let mut state = self.state.lock().unwrap();
        if matches!(*state, State::Finishing(drag) if drag.hwnd == hwnd && drag.owner == owner) {
            *state = State::Idle;
            true
        } else {
            false
        }
    }

    pub(super) fn process_next(
        &self,
        position: impl FnOnce(DragMotion, Point) -> Result<Placed, ()>,
        publish: impl FnOnce(DragMotion, ModifierRelease, Point) -> bool,
    ) {
        let (drag, preview, released) = {
            let mut state = self.state.lock().unwrap();
            loop {
                match &mut *state {
                    State::Held(drag, preview) => {
                        if let Preview::Pending(_) = preview {
                            break (*drag, std::mem::replace(preview, Preview::Empty), None);
                        }
                    }
                    State::Released(drag, release, preview) => {
                        let work = (*drag, *preview, Some(*release));
                        *state = State::Finishing(*drag);
                        break work;
                    }
                    _ => {}
                }
                state = self.wake.wait(state).unwrap();
            }
        };
        if let Some(mut release) = released {
            // Publish only after all admitted writes have returned, including the
            // last resize sample. Failure still needs the WM's recovery path.
            let result = match preview {
                Preview::Empty => Ok(Placed::Move), // no sample, so no size change
                Preview::Pending(point) => position(drag, point),
                Preview::SettledResize(result) => result,
            };
            let delta = match result {
                Ok(Placed::Resize(delta)) if release.has_target() => delta,
                Ok(_) => (0, 0),
                Err(()) => {
                    release = ModifierRelease::cancelled(release.point);
                    (0, 0)
                }
            };
            // A cancellation is delivered only after any in-flight preview drained.
            // Only the layout consumer retires a successful handoff.
            if !publish(drag, release, delta) {
                self.complete(drag.hwnd, drag.owner);
            }
        } else if let Preview::Pending(point) = preview {
            let result = position(drag, point);
            if matches!(drag.geometry, DragGeometry::Resize { .. }) {
                // A pending sample supersedes any settled result. Otherwise carry
                // exact completion (including failure) over the button-up boundary.
                match &mut *self.state.lock().unwrap() {
                    State::Held(_, preview @ Preview::Empty) => {
                        *preview = Preview::SettledResize(result)
                    }
                    State::Released(_, release, preview @ Preview::Empty)
                        if release.has_target() =>
                    {
                        *preview = Preview::SettledResize(result);
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modifier_drag_route::WorkspaceRouteIdentity;
    use std::sync::{Arc, mpsc};
    use std::thread;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(3);
    const FIRST: DragMotion = DragMotion {
        hwnd: 101,
        owner: (201, 301),
        start: (50, 60),
        geometry: DragGeometry::Move { outer_origin: (20, 30) },
    };
    const OTHER: DragMotion = DragMotion { hwnd: 102, ..FIRST };
    const RESIZE: DragMotion = DragMotion {
        geometry: DragGeometry::Resize { origin: (0, 0), size: (350, 280), edges: (1, 1) },
        ..FIRST
    };

    fn target_at(point: Point) -> ModifierRelease {
        ModifierRelease::capture(point, 1, &mut WorkspaceRouteIdentity::default())
    }

    #[test]
    fn stalled_preview_discards_intermediate_samples() {
        let mailbox = Arc::new(DragMailbox::new());
        let (observed, moved) = mpsc::channel();
        let (resume, held) = mpsc::channel();
        assert!(mailbox.begin(FIRST));
        let worker = Arc::clone(&mailbox);
        let producer = thread::spawn(move || {
            worker.process_next(
                |drag, point| {
                    observed.send((drag, point)).unwrap();
                    held.recv_timeout(WAIT).unwrap();
                    Ok(Placed::Move)
                },
                |_, _, _| panic!("preview committed"),
            );
            worker.process_next(
                |drag, point| {
                    observed.send((drag, point)).unwrap();
                    Ok(Placed::Move)
                },
                |_, _, _| panic!("preview committed"),
            );
        });
        mailbox.preview((1, -1));
        assert_eq!(moved.recv_timeout(WAIT).unwrap(), (FIRST, (1, -1)));
        for i in 2..=120 {
            mailbox.preview((i, -i));
        }
        resume.send(()).unwrap();
        assert_eq!(moved.recv_timeout(WAIT).unwrap(), (FIRST, (120, -120)));
        producer.join().unwrap();
    }

    #[test]
    fn release_replaces_pending_preview_and_preserves_the_grabbed_window_and_point() {
        let mailbox = Arc::new(DragMailbox::new());
        let (reported, steps) = mpsc::channel();
        let (resume, held) = mpsc::channel();
        let (publish, publishing) = mpsc::channel();
        let release_point = (-30, 71);
        let expected_release = target_at(release_point);
        assert!(mailbox.begin(FIRST));
        let worker = Arc::clone(&mailbox);
        let producer = thread::spawn(move || {
            worker.process_next(
                |drag, point| {
                    reported.send(("in flight", drag, point)).unwrap();
                    held.recv_timeout(WAIT).unwrap();
                    reported.send(("drained", drag, point)).unwrap();
                    Ok(Placed::Move)
                },
                |_, _, _| panic!("preview committed"),
            );
            worker.process_next(
                |drag, point| {
                    reported.send(("final position", drag, point)).unwrap();
                    Ok(Placed::Move)
                },
                |drag, release, delta| {
                    assert_eq!(delta, (0, 0));
                    assert_eq!(release, expected_release);
                    reported
                        .send(("release event", drag, release.point))
                        .unwrap();
                    publishing.recv_timeout(WAIT).unwrap();
                    true
                },
            );
        });
        mailbox.preview((10, 20));
        let next = || steps.recv_timeout(WAIT).unwrap();
        assert_eq!(next(), ("in flight", FIRST, (10, 20)));
        mailbox.preview((25, 80));
        mailbox.release(expected_release);
        mailbox.preview((900, 500));
        assert!(
            !mailbox.begin(OTHER),
            "accepted a successor while a native move was stuck"
        );
        assert!(mailbox.owns(FIRST.hwnd));
        assert!(!mailbox.owns(OTHER.hwnd));
        assert!(matches!(steps.try_recv(), Err(mpsc::TryRecvError::Empty)));
        resume.send(()).unwrap();
        assert_eq!(next(), ("drained", FIRST, (10, 20)));
        assert_eq!(next(), ("final position", FIRST, release_point));
        assert_eq!(next(), ("release event", FIRST, release_point));
        assert_eq!(FIRST.delta_at(release_point), (-80, 11));
        assert!(
            !mailbox.begin(OTHER),
            "accepted a successor during drop publication"
        );
        publish.send(()).unwrap();
        producer.join().unwrap();
        assert!(
            mailbox.owns(FIRST.hwnd),
            "send retired the move before layout applied"
        );
        assert!(!mailbox.begin(OTHER));
        assert!(!mailbox.complete(OTHER.hwnd, OTHER.owner));
        assert!(!mailbox.complete(FIRST.hwnd, (202, 302)));
        assert!(mailbox.owns(FIRST.hwnd));
        assert!(mailbox.complete(FIRST.hwnd, FIRST.owner));
        assert!(!mailbox.owns(FIRST.hwnd));
        assert!(mailbox.begin(OTHER));
    }

    #[test]
    fn failed_final_move_does_not_commit_and_allows_a_fresh_gesture() {
        let mailbox = Arc::new(DragMailbox::new());
        let (observed, steps) = mpsc::channel();
        assert!(mailbox.begin(FIRST));
        mailbox.release(target_at((69, 72)));
        let replacement = DragMotion {
            owner: (202, 302),
            ..FIRST
        };
        let worker = Arc::clone(&mailbox);
        let producer = thread::spawn(move || {
            worker.process_next(
                |drag, point| {
                    observed.send(("failed position", drag, point)).unwrap();
                    Err(())
                },
                |drag, release, delta| {
                    assert_eq!(delta, (0, 0));
                    assert_eq!(
                        release,
                        ModifierRelease::cancelled((69, 72)),
                        "a failed native move committed"
                    );
                    observed.send(("cancelled", drag, release.point)).unwrap();
                    false // The consumer is unavailable; relinquish the slot locally.
                },
            );
            observed.send(("retired", FIRST, (69, 72))).unwrap();
            worker.process_next(
                |drag, point| {
                    observed
                        .send(("replacement position", drag, point))
                        .unwrap();
                    Ok(Placed::Move)
                },
                |drag, release, delta| {
                    assert_eq!(delta, (0, 0));
                    observed
                        .send(("replacement commit", drag, release.point))
                        .unwrap();
                    true
                },
            );
        });
        let next = || steps.recv_timeout(WAIT).unwrap();
        assert_eq!(next(), ("failed position", FIRST, (69, 72)));
        assert_eq!(next(), ("cancelled", FIRST, (69, 72)));
        assert_eq!(next(), ("retired", FIRST, (69, 72)));
        assert!(mailbox.begin(replacement));
        mailbox.release(target_at((80, 90)));
        assert_eq!(next(), ("replacement position", replacement, (80, 90)));
        assert_eq!(next(), ("replacement commit", replacement, (80, 90)));
        producer.join().unwrap();
    }

    #[test]
    fn cancelled_release_waits_for_the_in_flight_preview_before_handing_off_retile() {
        cancelled_release_drains(FIRST);
        cancelled_release_drains(RESIZE);
    }

    fn cancelled_release_drains(gesture: DragMotion) {
        let mailbox = Arc::new(DragMailbox::new());
        let (observed, steps) = mpsc::channel();
        let (resume, held) = mpsc::channel();
        assert!(mailbox.begin(gesture));
        let worker = Arc::clone(&mailbox);
        let producer = thread::spawn(move || {
            worker.process_next(
                |_, _| {
                    observed.send("entered").unwrap();
                    held.recv_timeout(WAIT).unwrap();
                    observed.send("drained").unwrap();
                    Ok(if gesture == RESIZE {
                        Placed::Resize((17, -11))
                    } else {
                        Placed::Move
                    })
                },
                |_, _, _| panic!("preview committed"),
            );
            worker.process_next(
                |_, _| panic!("a cancelled release performed a final placement"),
                |drag, release, delta| {
                    assert_eq!(delta, (0, 0));
                    assert_eq!(drag, gesture);
                    assert_eq!(release, ModifierRelease::cancelled((-41, 15)));
                    observed.send("cancel").unwrap();
                    true
                },
            );
        });
        mailbox.preview((10, 20));
        let next = || steps.recv_timeout(WAIT).unwrap();
        assert_eq!(next(), "entered");
        mailbox.preview((30, 50));
        mailbox.release(ModifierRelease::cancelled((-41, 15)));
        assert!(matches!(steps.try_recv(), Err(mpsc::TryRecvError::Empty)));
        resume.send(()).unwrap();
        assert_eq!(next(), "drained");
        assert_eq!(next(), "cancel");
        producer.join().unwrap();
        assert!(mailbox.owns(gesture.hwnd));
        assert!(mailbox.complete(gesture.hwnd, gesture.owner));
        assert!(mailbox.begin(OTHER));
    }

    #[test]
    fn resize_without_a_mouse_sample_has_zero_delta_even_at_a_different_release_point() {
        let mailbox = DragMailbox::new();
        let release = target_at((900, 700));
        assert!(mailbox.begin(RESIZE));
        mailbox.release(release);
        mailbox.process_next(
            |_, _| panic!("button-up invented a resize sample"),
            |drag, captured, delta| {
                assert_eq!((drag, captured, delta), (RESIZE, release, (0, 0)));
                true
            },
        );
    }

    #[test]
    fn resize_publishes_the_in_flight_sample_that_settles_after_button_up() {
        let mailbox = DragMailbox::new();
        let release = target_at((900, 700));
        assert!(mailbox.begin(RESIZE));
        mailbox.preview((10, 20));
        mailbox.process_next(
            |drag, point| {
                assert_eq!((drag, point), (RESIZE, (10, 20)));
                mailbox.release(release);
                Ok(Placed::Resize((17, -11)))
            },
            |_, _, _| panic!("preview published a release"),
        );
        mailbox.process_next(
            |_, _| panic!("button-up duplicated the native resize"),
            |drag, captured, delta| {
                assert_eq!((drag, captured, delta), (RESIZE, release, (17, -11)));
                true
            },
        );
    }

    #[test]
    fn resize_release_cancels_when_its_last_in_flight_sample_fails() {
        let mailbox = Arc::new(DragMailbox::new());
        let (entered, entering) = mpsc::channel();
        let (resume, held) = mpsc::channel();
        let (published, received) = mpsc::channel();
        let release = target_at((900, 700));
        assert!(mailbox.begin(RESIZE));
        let worker = Arc::clone(&mailbox);
        let producer = thread::spawn(move || {
            worker.process_next(
                |drag, point| {
                    assert_eq!((drag, point), (RESIZE, (10, 20)));
                    entered.send(()).unwrap();
                    held.recv_timeout(WAIT).unwrap();
                    Err(())
                },
                |_, _, _| panic!("preview published a release"),
            );
            worker.process_next(
                |_, _| panic!("resize invented a final placement without a sample"),
                |drag, result, delta| {
                    published.send((drag, result, delta)).unwrap();
                    true
                },
            );
        });
        mailbox.preview((10, 20));
        entering.recv_timeout(WAIT).unwrap();
        mailbox.release(release);
        assert!(!mailbox.begin(OTHER));
        assert!(matches!(received.try_recv(), Err(mpsc::TryRecvError::Empty)));
        resume.send(()).unwrap();
        assert_eq!(
            received.recv_timeout(WAIT).unwrap(),
            (RESIZE, ModifierRelease::cancelled(release.point), (0, 0)),
        );
        producer.join().unwrap();
        assert!(!mailbox.begin(OTHER));
        assert!(mailbox.complete(RESIZE.hwnd, RESIZE.owner));
        assert!(mailbox.begin(OTHER));
    }

    #[test]
    fn resize_release_cancels_when_its_last_sample_failed_before_button_up() {
        let mailbox = DragMailbox::new();
        let release = target_at((900, 700));
        assert!(mailbox.begin(RESIZE));
        mailbox.preview((10, 20));
        mailbox.process_next(
            |drag, point| {
                assert_eq!((drag, point), (RESIZE, (10, 20)));
                Err(())
            },
            |_, _, _| panic!("preview published a release"),
        );
        mailbox.release(release);
        mailbox.process_next(
            |_, _| panic!("resize invented a final placement without a sample"),
            |drag, result, delta| {
                assert_eq!(
                    (drag, result, delta),
                    (RESIZE, ModifierRelease::cancelled(release.point), (0, 0))
                );
                true
            },
        );
    }

    #[test]
    fn resize_release_preserves_route_after_a_newer_successful_preview() {
        let mailbox = DragMailbox::new();
        let release = target_at((900, 700));
        assert!(mailbox.begin(RESIZE));
        for (point, placed) in [
            ((10, 20), Err(())),
            ((30, 40), Ok(Placed::Resize((17, -11)))),
        ] {
            mailbox.preview(point);
            mailbox.process_next(
                |drag, sample| {
                    assert_eq!((drag, sample), (RESIZE, point));
                    placed
                },
                |_, _, _| panic!("preview published a release"),
            );
        }
        mailbox.release(release);
        mailbox.process_next(
            |_, _| panic!("resize invented a final placement without a sample"),
            |drag, result, delta| {
                assert_eq!((drag, result, delta), (RESIZE, release, (17, -11)));
                true
            },
        );
    }

    #[test]
    fn resize_release_drains_latest_sample_before_publish_and_keeps_button_up_route() {
        for (preview_succeeds, succeeds) in [(true, true), (true, false), (false, true)] {
            let mailbox = Arc::new(DragMailbox::new());
            let (resume, held) = mpsc::channel();
            let (sent, received) = mpsc::channel();
            let release = target_at((900, 700));
            assert!(mailbox.begin(RESIZE));
            let worker = Arc::clone(&mailbox);
            let producer = thread::spawn(move || {
                worker.process_next(
                    |drag, point| {
                        assert_eq!((drag, point), (RESIZE, (10, 20)));
                        sent.send("preview entered").unwrap();
                        held.recv_timeout(WAIT).unwrap();
                        sent.send("preview drained").unwrap();
                        preview_succeeds.then_some(Placed::Resize((5, 6))).ok_or(())
                    },
                    |_, _, _| panic!("preview published a release"),
                );
                worker.process_next(
                    |drag, point| {
                        assert_eq!((drag, point), (RESIZE, (30, 40)));
                        sent.send("latest sample drained").unwrap();
                        succeeds.then_some(Placed::Resize((17, -11))).ok_or(())
                    },
                    |drag, result, delta| {
                        assert_eq!(drag, RESIZE);
                        assert_eq!(result, if succeeds { release } else { ModifierRelease::cancelled(release.point) });
                        assert_eq!(delta, if succeeds { (17, -11) } else { (0, 0) });
                        sent.send("release published").unwrap();
                        true
                    },
                );
            });
            let next = || received.recv_timeout(WAIT).unwrap();
            mailbox.preview((10, 20));
            assert_eq!(next(), "preview entered");
            mailbox.preview((20, 30));
            mailbox.preview((30, 40));
            mailbox.release(release);
            mailbox.preview((50, 60));
            assert!(matches!(received.try_recv(), Err(mpsc::TryRecvError::Empty)));
            resume.send(()).unwrap();
            assert_eq!(next(), "preview drained");
            assert_eq!(next(), "latest sample drained");
            assert_eq!(next(), "release published");
            producer.join().unwrap();
            assert!(!mailbox.begin(OTHER), "accepted another resize before WM apply");
            assert!(mailbox.complete(RESIZE.hwnd, RESIZE.owner));
            assert!(mailbox.begin(OTHER));
        }
    }
}
