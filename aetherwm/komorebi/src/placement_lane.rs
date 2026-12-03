//! Per-HWND admission order for native placement. No native work under the registry lock.
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, Weak};

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Lane {
    pending: VecDeque<Job>,
    active: bool,
    animation: Weak<AnimationTicket>,
}

#[derive(Clone)]
pub(crate) struct Animation {
    ticket: Arc<AnimationTicket>,
}

struct AnimationTicket {
    hwnd: isize,
}

static LANES: LazyLock<Mutex<HashMap<isize, Lane>>> = LazyLock::new(Mutex::default);

pub(crate) fn animate(hwnd: isize) -> Animation {
    let ticket = Arc::new(AnimationTicket { hwnd });
    LANES.lock().unwrap().entry(hwnd).or_default().animation = Arc::downgrade(&ticket);
    Animation { ticket }
}

// Dropping several handles concurrently cannot miss retirement: Arc drops the
// shared payload exactly once, after the last strong reference is released.
impl Drop for AnimationTicket {
    fn drop(&mut self) {
        let mut lanes = LANES.lock().unwrap();
        if let Some(lane) = lanes.get(&self.hwnd)
            && !lane.active
            && std::ptr::eq(lane.animation.as_ptr(), self)
        {
            lanes.remove(&self.hwnd);
        }
    }
}

pub(crate) fn is_pending(hwnd: isize) -> bool {
    LANES
        .lock()
        .unwrap()
        .get(&hwnd)
        .is_some_and(|lane| lane.active || lane.animation.strong_count() != 0)
}

// Animation tickets are issued at logical intent, not at the delayed callback. Check and
// enqueue in one critical section. All successfully admitted writes preserve FIFO order.
fn admit(
    hwnd: isize,
    animation: Option<&Animation>,
    inline: bool,
    revokes_animation: bool,
    job: impl FnOnce(bool) -> Job,
) -> Option<Job> {
    let mut lanes = LANES.lock().unwrap();
    if let Some(animation) = animation {
        assert_eq!(hwnd, animation.ticket.hwnd);
        if !lanes
            .get(&hwnd)
            .is_some_and(|lane| lane.animation.as_ptr() == Arc::as_ptr(&animation.ticket))
        {
            return None;
        }
    }
    let lane = lanes.entry(hwnd).or_default();
    if revokes_animation {
        lane.animation = Weak::new();
    }
    if lane.active {
        lane.pending.push_back(job(false));
        None
    } else {
        lane.active = true;
        Some(job(inline))
    }
}

/// A launcher transfer must observe the native result before it publishes model
/// membership. Never queue this turn behind another writer under the WM lock.
pub(crate) fn try_inline<T>(hwnd: isize, write: impl FnOnce() -> T) -> Option<T> {
    {
        let mut lanes = LANES.lock().unwrap();
        let lane = lanes.entry(hwnd).or_default();
        if lane.active {
            return None;
        }
        lane.active = true;
        lane.animation = Weak::new();
    }
    let result = write();
    if let Some(next) = take_next(hwnd) {
        start(hwnd, next);
    }
    Some(result)
}

/// Reserve this exact group before a rollback-capable native geometry turn.
/// A busy or animating peer refuses the whole turn without queuing anything.
pub(crate) fn try_inline_group<T>(hwnds: &[isize], write: impl FnOnce() -> T) -> Option<T> {
    {
        let mut lanes = LANES.lock().unwrap();
        if hwnds.iter().any(|hwnd| lanes.get(hwnd).is_some_and(|lane| {
            lane.active || lane.animation.strong_count() != 0
        })) {
            return None;
        }
        for &hwnd in hwnds {
            lanes.entry(hwnd).or_default().active = true;
        }
    }
    let result = write();
    for &hwnd in hwnds {
        if let Some(next) = take_next(hwnd) {
            start(hwnd, next);
        }
    }
    Some(result)
}

fn take_next(hwnd: isize) -> Option<Job> {
    let mut lanes = LANES.lock().unwrap();
    let lane = lanes.get_mut(&hwnd).unwrap();
    if let Some(job) = lane.pending.pop_front() {
        return Some(job);
    }
    lane.active = false;
    if lane.animation.strong_count() == 0 {
        lanes.remove(&hwnd);
    }
    None
}

fn start(hwnd: isize, first: Job) {
    // No fixed pool: one unresponsive HWND cannot exhaust the capacity of peer HWNDs.
    // The thread exits when this HWND's admitted FIFO drains.
    std::thread::spawn(move || {
        let mut next = Some(first);
        while let Some(job) = next {
            job();
            next = take_next(hwnd);
        }
    });
}

fn run_inline(hwnd: isize, job: Job) {
    job();
    if let Some(next) = take_next(hwnd) {
        start(hwnd, next);
    }
}

/// Reserve under a producer's data lock, then invoke the returned turn only
/// after dropping that lock. A busy target retains the operation for its writer.
pub(crate) fn reserve(
    hwnd: isize,
    inline: bool,
    write: impl FnOnce() + Send + 'static,
) -> impl FnOnce() {
    let first = admit(hwnd, None, true, true, |_| Box::new(write));
    move || {
        if let Some(job) = first {
            if inline {
                run_inline(hwnd, job);
            } else {
                start(hwnd, job);
            }
        }
    }
}

/// Use `inline` only for calls that were already synchronous. If another write owns the
/// HWND, never wait under a caller's WM, park ledger, or stack lock; retain the write.
/// Return the native result if it ran inline, otherwise acknowledge admission only.
pub(crate) fn dispatch<T: Send + 'static>(
    hwnd: isize,
    inline: bool,
    animation: Option<&Animation>,
    job: impl FnOnce() -> T + Send + 'static,
    on_deferred: impl FnOnce(T) + Send + 'static,
) -> Option<T> {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let make_job = |ran_inline| -> Job {
        Box::new(move || {
            let result = job();
            if ran_inline {
                let _ = send.send(result);
            } else {
                on_deferred(result);
            }
        })
    };
    match admit(hwnd, animation, inline, animation.is_none(), make_job) {
        Some(job) if inline => {
            run_inline(hwnd, job);
            Some(
                receive
                    .recv()
                    .expect("inline placement did not return a result"),
            )
        }
        first => {
            // Deferred native errors belong to the worker, not to the caller.
            if let Some(job) = first {
                start(hwnd, job);
            }
            None
        }
    }
}

/// Only the dedicated modifier preview worker (or a fixture) can wait for settlement.
pub(crate) fn wait<T: Send + 'static>(hwnd: isize, job: impl FnOnce() -> T + Send + 'static) -> T {
    wait_for(hwnd, None, job).expect("unconditional placement was not settled")
}

pub(crate) fn wait_for<T: Send + 'static>(
    hwnd: isize,
    animation: Option<&Animation>,
    job: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let job = Box::new(move || {
        let _ = send.send(job());
    });
    if let Some(job) = admit(hwnd, animation, true, animation.is_none(), |_| job) {
        run_inline(hwnd, job);
    }
    receive.recv().ok()
}

/// A marker behind the work already admitted on this HWND, without waiting
/// for another thread. Prior turns have returned, not necessarily succeeded.
pub(crate) fn after_pending(hwnd: isize, marker: impl FnOnce() + Send + 'static) {
    let job = Box::new(marker);
    if let Some(job) = admit(hwnd, None, true, false, |_| job) {
        run_inline(hwnd, job);
    }
}

pub(crate) fn completion(hwnd: isize) -> std::sync::mpsc::Receiver<()> {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    after_pending(hwnd, move || {
        let _ = send.send(());
    });
    receive
}

#[cfg(test)]
pub(crate) fn settled(hwnd: isize) -> std::sync::mpsc::Receiver<()> {
    completion(hwnd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    const WATCHDOG: Duration = Duration::from_secs(2);

    #[test]
    fn first_tile_group_is_inline_only_and_owns_every_peer_until_inverse() {
        let child = 18110;
        let peer = 18111;
        let next = reserve(peer, true, || {});
        assert_eq!(try_inline_group(&[child, peer], || panic!("busy group ran")), None::<()>);
        assert!(!is_pending(child));
        next();
        let (send, receive) = channel();
        assert_eq!(try_inline_group(&[child, peer], || {
            let next = reserve(peer, true, move || { send.send(()).unwrap(); });
            next();
            assert!(try_inline(child, || ()).is_none());
            assert!(receive.try_recv().is_err(), "a later peer turn escaped the transaction");
        }), Some(()));
        receive.recv_timeout(WATCHDOG).unwrap();
    }

    #[test]
    fn inline_only_transfer_never_enqueues_a_late_write() {
        let run = reserve(201, true, || {});
        assert_eq!(
            try_inline(201, || panic!("busy turn was retained")),
            None::<()>
        );
        assert_eq!(try_inline(202, || 7), Some(7));
        run();
        assert_eq!(try_inline(201, || 8), Some(8));
    }

    #[test]
    fn recovery_blocks_only_its_own_fifo_before_native_entry_and_in_callback() {
        for (hwnd, after_entry) in [(17, false), (18, true)] {
            let (observed, read) = channel();
            let (entered, entry) = channel();
            let (unblock, blocked) = channel();
            let recovery = observed.clone();
            dispatch(
                hwnd,
                false,
                None,
                move || {
                    if after_entry {
                        recovery.send("recovery").unwrap();
                    }
                    entered.send(()).unwrap();
                    blocked.recv_timeout(WATCHDOG).unwrap();
                    if !after_entry {
                        recovery.send("recovery").unwrap();
                    }
                },
                |_| {},
            );
            entry.recv_timeout(WATCHDOG).unwrap();
            for action in ["park", "unpark", "layout"] {
                let observed = observed.clone();
                assert!(
                    dispatch(
                        hwnd,
                        true,
                        None,
                        move || observed.send(action).unwrap(),
                        |_| {}
                    )
                    .is_none()
                );
            }
            assert_eq!(wait(hwnd + 10, || "peer"), "peer");
            if after_entry {
                assert_eq!(read.try_recv().unwrap(), "recovery");
            }
            assert!(read.try_recv().is_err());
            unblock.send(()).unwrap();
            settled(hwnd).recv_timeout(WATCHDOG).unwrap();
            if !after_entry {
                assert_eq!(read.try_recv().unwrap(), "recovery");
            }
            assert_eq!(
                read.try_iter().collect::<Vec<_>>(),
                ["park", "unpark", "layout"]
            );
        }
    }

    #[test]
    fn already_admitted_nonblocking_placement_drains_before_recovery() {
        let hwnd = 21;
        let (observed, read) = channel();
        let (entered, entry) = channel();
        let (unblock, blocked) = channel();
        let prior = observed.clone();
        dispatch(
            hwnd,
            false,
            None,
            move || {
                entered.send(()).unwrap();
                blocked.recv_timeout(WATCHDOG).unwrap();
                prior.send("prior native return").unwrap();
            },
            |_| {},
        );
        entry.recv_timeout(WATCHDOG).unwrap();
        dispatch(
            hwnd,
            false,
            None,
            move || observed.send("recovery native entry").unwrap(),
            |_| {},
        );
        assert!(read.try_recv().is_err());
        unblock.send(()).unwrap();
        settled(hwnd).recv_timeout(WATCHDOG).unwrap();
        assert_eq!(
            read.try_iter().collect::<Vec<_>>(),
            ["prior native return", "recovery native entry"]
        );
    }

    #[test]
    fn park_reserves_under_ledger_but_captures_its_origin_at_its_native_turn() {
        let hwnd = 20;
        let ledger = Arc::new(Mutex::new(None));
        let physical = Arc::new(Mutex::new("preview"));
        let (entered, entry) = channel();
        let (unblock, blocked) = channel();
        let visible = Arc::clone(&physical);
        dispatch(
            hwnd,
            false,
            None,
            move || {
                entered.send(()).unwrap();
                blocked.recv_timeout(WATCHDOG).unwrap();
                *visible.lock().unwrap() = "restored tile";
            },
            |_| {},
        );
        entry.recv_timeout(WATCHDOG).unwrap();
        let park = {
            let state = ledger.lock().unwrap();
            let ledger = Arc::clone(&ledger);
            let physical = Arc::clone(&physical);
            let park = reserve(hwnd, true, move || {
                let mut position = physical.lock().unwrap();
                *ledger.lock().unwrap() = Some(*position);
                *position = "parked";
            });
            assert!(state.is_none());
            park
        };
        park();
        assert_eq!(*physical.lock().unwrap(), "preview");
        assert!(ledger.try_lock().is_ok());
        unblock.send(()).unwrap();
        settled(hwnd).recv_timeout(WATCHDOG).unwrap();
        assert_eq!(*physical.lock().unwrap(), "parked");
        assert_eq!(*ledger.lock().unwrap(), Some("restored tile"));
    }

    #[test]
    fn a_late_animation_callback_cannot_outlive_a_new_placement() {
        let hwnd = 19;
        let old = animate(hwnd);
        assert!(is_pending(hwnd));
        assert_eq!(dispatch(hwnd, true, Some(&old), || 1, |_| {}), Some(1));
        wait(hwnd, || {});
        assert!(!is_pending(hwnd));
        assert_eq!(
            dispatch(hwnd, true, Some(&old), || panic!("stale placement"), |_| {}),
            None::<()>
        );
        let fresh = animate(hwnd);
        assert_eq!(dispatch(hwnd, true, Some(&fresh), || 2, |_| {}), Some(2));
        drop(fresh);
        assert!(!is_pending(hwnd));
    }

    #[test]
    fn concurrent_final_ticket_drops_remove_the_idle_lane() {
        let hwnd = 22;
        for _ in 0..128 {
            let ticket = animate(hwnd);
            let barrier = std::sync::Barrier::new(8);
            std::thread::scope(|scope| {
                for _ in 0..7 {
                    let ticket = ticket.clone();
                    let barrier = &barrier;
                    scope.spawn(move || {
                        barrier.wait();
                        drop(ticket);
                    });
                }
                barrier.wait();
                drop(ticket);
            });
            assert!(!LANES.lock().unwrap().contains_key(&hwnd));
        }
    }

    #[test]
    fn final_drop_preserves_a_replacement_and_a_busy_lane() {
        let hwnd = 23;
        let older = animate(hwnd);
        let current = animate(hwnd);
        drop(older);
        assert!(is_pending(hwnd));
        let turn = reserve(hwnd, true, || {});
        // reserve revokes the older animation; a new ticket can arrive before
        // this reserved write starts. Its last drop must leave the active FIFO.
        let newest = animate(hwnd);
        drop((current, newest));
        assert!(is_pending(hwnd));
        turn();
        assert!(!LANES.lock().unwrap().contains_key(&hwnd));
    }
}
