//! Foreground receipt for the real visibility write, not a grace-period ignore.
use std::num::NonZeroU64;
use std::sync::Mutex;

#[derive(Debug)]
struct Hide {
    source: isize,
    observed: Option<isize>,
}

#[derive(Debug)]
struct Foreground {
    visit: NonZeroU64,
    baseline: Option<isize>,
    own_fallback: bool,
    hiding: Option<Hide>,
    interrupted: bool,
}

impl Foreground {
    fn new(visit: NonZeroU64, baseline: Option<isize>) -> Self {
        Self {
            visit,
            baseline,
            own_fallback: false,
            hiding: None,
            interrupted: false,
        }
    }

    fn enter_hide(&mut self, hwnd: isize, before: Option<isize>) -> bool {
        if self.interrupted
            || self.hiding.is_some()
            || before != Some(hwnd)
            || before != self.baseline
        {
            return false;
        }
        self.hiding = Some(Hide {
            source: hwnd,
            observed: None,
        });
        true
    }

    fn finish_hide(&mut self, success: bool, after: Option<isize>) {
        let Some(hide) = self.hiding.take() else {
            return;
        };
        if !success
            || hide
                .observed
                .is_some_and(|observed| Some(observed) != after)
        {
            self.interrupted |= hide.observed.is_some();
            return;
        }
        self.own_fallback |= self.baseline != after;
        self.baseline = after;
    }

    fn observe(&mut self, hwnd: isize) {
        if let Some(hide) = self.hiding.as_mut() {
            if hwnd != hide.source {
                if hide.observed.is_some_and(|seen| seen != hwnd) {
                    self.interrupted = true;
                }
                hide.observed = Some(hwnd);
            }
        } else if self.baseline != Some(hwnd) {
            self.interrupted = true;
        }
    }

    fn accepts(&self, actual: Option<isize>) -> bool {
        !self.interrupted
            && (actual.is_none()
                || self.baseline == actual
                || self.hiding.as_ref().is_some_and(|h| h.observed == actual))
    }

    fn suppress_model_follow(&self, hwnd: isize) -> bool {
        // ObjectFocus can precede SystemForeground during the call. Following
        // it here would itself move the model to a peer display before the
        // native visibility result can attribute the fallback.
        !self.interrupted
            && (self.hiding.is_some() || (self.own_fallback && self.baseline == Some(hwnd)))
    }
}

static FOREGROUND: Mutex<Option<Foreground>> = Mutex::new(None);

pub(crate) fn start(visit: NonZeroU64, prior: Option<isize>) {
    *FOREGROUND.lock().unwrap() = Some(Foreground::new(visit, prior));
}

pub(crate) fn retire(visit: NonZeroU64) {
    let mut state = FOREGROUND.lock().unwrap();
    if state.as_ref().is_some_and(|current| current.visit == visit) {
        *state = None;
    }
}

pub(crate) fn observe_app(hwnd: isize) {
    if let Some(current) = FOREGROUND.lock().unwrap().as_mut() {
        current.observe(hwnd);
    }
}

pub(crate) fn accepts(visit: NonZeroU64, actual: Option<isize>) -> Option<bool> {
    FOREGROUND
        .lock()
        .unwrap()
        .as_ref()
        .filter(|current| current.visit == visit)
        .map(|current| current.accepts(actual))
}


pub(crate) fn suppress_model_follow(visit: NonZeroU64, hwnd: isize) -> bool {
    FOREGROUND
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|current| current.visit == visit && current.suppress_model_follow(hwnd))
}

pub(crate) fn enter(visit: NonZeroU64, hwnd: isize, before: Option<isize>) -> bool {
    FOREGROUND
        .lock()
        .unwrap()
        .as_mut()
        .is_some_and(|current| current.visit == visit && current.enter_hide(hwnd, before))
}

pub(crate) fn finish(visit: NonZeroU64, success: bool, after: Option<isize>) {
    if let Some(current) = FOREGROUND.lock().unwrap().as_mut()
        && current.visit == visit
    {
        current.finish_hide(success, after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_peer_fallback_observed_before_or_after_the_write_returns() {
        for delayed in [false, true] {
            let mut state = Foreground::new(NonZeroU64::MIN, Some(12));
            assert!(state.enter_hide(12, Some(12)));
            if !delayed {
                state.observe(21);
            }
            assert!(state.suppress_model_follow(21));
            state.finish_hide(true, Some(21));
            if delayed {
                state.observe(21);
            }
            assert!(state.accepts(Some(21)));
            assert!(state.suppress_model_follow(21));
            state.observe(22);
            state.observe(21);
            assert!(
                !state.accepts(Some(21)),
                "foreground ABA must not resurrect the visit"
            );
        }
    }

    #[test]
    fn refuses_focus_not_explained_by_the_exact_native_turn() {
        let mut outside = Foreground::new(NonZeroU64::MIN, Some(12));
        assert!(!outside.enter_hide(13, Some(12)));
        outside.observe(21);
        assert!(!outside.accepts(Some(21)));

        for (success, actual) in [(false, Some(21)), (true, Some(22))] {
            let mut state = Foreground::new(NonZeroU64::MIN, Some(12));
            assert!(state.enter_hide(12, Some(12)));
            state.observe(21);
            state.finish_hide(success, actual);
            assert!(!state.accepts(actual));
        }
    }
}
