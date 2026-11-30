//! One settlement owner for a grouped hide. The native effects still run in
//! their existing HWND FIFOs; only participating hides wait for this baton.
use std::num::NonZeroU64;
use std::sync::{Arc, Condvar, Mutex};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Visibility {
    Applied,
    OwnerRetired,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Phase {
    Hide,
    Return,
}

struct Flight {
    visit: NonZeroU64,
    phase: Phase,
    result: Option<bool>, // all native turns returned; true if one failed
    presses: Vec<u64>,
}

static FLIGHT: Mutex<Option<Flight>> = Mutex::new(None);

/// Called on the WM owner. Do not replace a previously accepted press or
/// perform a deferred action on a lane worker.
pub(crate) fn defer_press(revision: u64) -> Result<bool, &'static str> {
    let mut flight = FLIGHT.lock().unwrap();
    let Some(flight) = flight.as_mut() else {
        return Ok(false);
    };
    const MAX_PENDING: usize = 32;
    if flight.presses.len() == MAX_PENDING {
        return Err("desktop reveal input queue is full");
    }
    flight.presses.push(revision);
    Ok(true)
}

pub(crate) fn take_settled(visit: NonZeroU64) -> Option<(Phase, bool, Vec<u64>)> {
    let mut flight = FLIGHT.lock().unwrap();
    let active = flight.as_ref().filter(|active| active.visit == visit)?;
    let failed = active.result?;
    Some((active.phase, failed, flight.take().unwrap().presses))
}

type Wake = Box<dyn FnOnce(NonZeroU64) + Send>;

struct Progress {
    next: usize,
    outcomes: Vec<Option<Visibility>>,
    wake: Option<Wake>,
}

struct Group {
    visit: NonZeroU64,
    progress: Mutex<Progress>,
    ready: Condvar,
}

pub(crate) struct Turn {
    group: Arc<Group>,
    index: usize,
}

pub(crate) fn begin(
    visit: NonZeroU64,
    count: usize,
    wake: impl FnOnce(NonZeroU64) + Send + 'static,
) -> Vec<Turn> {
    begin_phase(Phase::Hide, visit, count, wake)
}

pub(crate) fn begin_return(
    visit: NonZeroU64,
    count: usize,
    wake: impl FnOnce(NonZeroU64) + Send + 'static,
) -> Vec<Turn> {
    begin_phase(Phase::Return, visit, count, wake)
}

fn begin_phase(
    phase: Phase,
    visit: NonZeroU64,
    count: usize,
    wake: impl FnOnce(NonZeroU64) + Send + 'static,
) -> Vec<Turn> {
    assert!(count > 0);
    let mut flight = FLIGHT.lock().unwrap();
    assert!(flight.is_none());
    *flight = Some(Flight {
        visit,
        phase,
        result: None,
        presses: Vec::new(),
    });
    let group = Arc::new(Group {
        visit,
        progress: Mutex::new(Progress {
            next: 0,
            outcomes: vec![None; count],
            wake: Some(Box::new(wake)),
        }),
        ready: Condvar::new(),
    });
    (0..count)
        .map(|index| Turn {
            group: Arc::clone(&group),
            index,
        })
        .collect()
}

impl Turn {
    // Invoked on the native lane, never on the admitting WM thread. All HWND
    // positions were reserved before opening the next WM command turn.
    pub(crate) fn enter(&self) {
        let progress = self.group.progress.lock().unwrap();
        drop(
            self.group
                .ready
                .wait_while(progress, |p| p.next != self.index)
                .unwrap(),
        );
    }

    // A refused (not admitted) member may retire out of order without waiting.
    pub(crate) fn finish(self, outcome: Visibility) {
        let group = &self.group;
        let mut progress = group.progress.lock().unwrap();
        assert!(progress.outcomes[self.index].replace(outcome).is_none());
        while progress
            .outcomes
            .get(progress.next)
            .is_some_and(Option::is_some)
        {
            progress.next += 1;
        }
        group.ready.notify_all();
        if progress.next != progress.outcomes.len() {
            return;
        }
        let failed = progress.outcomes.contains(&Some(Visibility::Failed));
        let wake = progress.wake.take().unwrap();
        drop(progress);
        let mut state = FLIGHT.lock().unwrap();
        let flight = state.as_mut().filter(|f| f.visit == group.visit).unwrap();
        if !failed && flight.presses.is_empty() {
            *state = None;
            return;
        }
        flight.result = Some(failed);
        drop(state);
        // The native event channel is bounded. Its sender must never block a
        // placement lane (or an admission that refused every member).
        let visit = group.visit;
        std::thread::spawn(move || wake(visit));
    }
}
