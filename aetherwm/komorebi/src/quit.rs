//! Quit has one owner: the main thread. Ingress only publishes a request.
use crate::desktop_settlement::Visibility;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Stop { ignore_restore: bool },
    CtrlC,
    EarlyShellCancelled,
}

impl Request {
    pub const fn ignore_restore(self) -> bool {
        matches!(
            self,
            Self::Stop {
                ignore_restore: true
            }
        )
    }

    pub const fn exit_code(self) -> i32 {
        match self {
            Self::Stop { .. } | Self::EarlyShellCancelled => 0,
            Self::CtrlC => 130,
        }
    }
}

#[derive(Default)]
struct Pending {
    active: Option<Request>,
    provisional_cancelled: bool,
    retry_after_restore: bool,
}

static REQUEST: Mutex<Pending> = Mutex::new(Pending {
    active: None,
    provisional_cancelled: false,
    retry_after_restore: false,
});
static REQUESTED: Condvar = Condvar::new();
static CLOSING: AtomicBool = AtomicBool::new(false);
static FINAL_VISIBILITY: AtomicBool = AtomicBool::new(false);

pub fn request(request: Request) {
    let mut pending = REQUEST.lock().unwrap();
    // A Stop might already be restoring windows when our shell disappears.
    // Don't interrupt that transaction, but retain cancellation if it refuses.
    if request == Request::EarlyShellCancelled {
        pending.provisional_cancelled = true;
    }
    if pending.active.is_none() {
        pending.active = Some(request);
        CLOSING.store(true, Ordering::Release);
        REQUESTED.notify_one();
    }
}

pub(crate) fn requested() -> bool {
    CLOSING.load(Ordering::Acquire)
}

pub fn wait() -> Request {
    let (request, retry) = {
        let mut pending = REQUESTED
            .wait_while(REQUEST.lock().unwrap(), |pending| pending.active.is_none())
            .unwrap();
        (pending.active.unwrap(), std::mem::take(&mut pending.retry_after_restore))
    };
    if retry {
        std::thread::sleep(Duration::from_secs(1));
    }
    request
}

// Only the main-thread quit owner may reopen ingress, under the WM lock, and
// only after every selected native receipt returned. Ordinary quit requires
// an explicit retry; a rejected provisional child cannot be adopted again.
pub(crate) fn resume_after_failed_restore() {
    let mut pending = REQUEST.lock().unwrap();
    FINAL_VISIBILITY.store(false, Ordering::Release);
    if pending.provisional_cancelled {
        pending.active = Some(Request::EarlyShellCancelled);
        pending.retry_after_restore = true;
        return;
    }
    pending.active = None;
    CLOSING.store(false, Ordering::Release);
}

// Seal ordinary visibility after the main thread gets the WM lock: let any
// command already applying under that lock finish before taking the exit snapshot.
pub(crate) fn begin_final_visibility() {
    FINAL_VISIBILITY.store(true, Ordering::Release);
}

pub(crate) fn final_visibility() -> bool {
    FINAL_VISIBILITY.load(Ordering::Acquire)
}

#[cfg(test)]
#[allow(dead_code)] // The source-extracted host fixture models independent process runs.
pub(crate) fn reset_final_visibility_for_fixture() {
    *REQUEST.lock().unwrap() = Pending::default();
    CLOSING.store(false, Ordering::Release);
    FINAL_VISIBILITY.store(false, Ordering::Release);
}

enum Receipt {
    Ordinary(Receiver<()>),
    Desktop(Receiver<Visibility>),
    Retired,
}

#[derive(Default)]
pub(crate) struct Restores(Vec<(isize, Receipt)>);

impl Restores {
    // Only track HWNDs for which we actually reserved a final visibility turn.
    pub(crate) fn track(&mut self, hwnd: isize) {
        self.0.push((
            hwnd,
            Receipt::Ordinary(crate::placement_lane::completion(hwnd)),
        ));
    }

    pub(crate) fn track_desktop(&mut self, hwnd: isize) -> std::sync::mpsc::Sender<Visibility> {
        let (send, receive) = std::sync::mpsc::channel();
        self.0.push((hwnd, Receipt::Desktop(receive)));
        send
    }

    pub(crate) fn retire_desktop(&mut self, hwnd: isize) {
        self.0.push((hwnd, Receipt::Retired));
    }

    pub(crate) fn settle(
        self,
        slow: impl Fn(isize),
        failed: impl Fn(isize),
        mut desktop: impl FnMut(isize, Visibility),
    ) -> bool {
        let mut restored = true;
        for (hwnd, done) in self.0 {
            match done {
                Receipt::Ordinary(done) => {
                    if wait_for(done, || slow(hwnd)).is_none() {
                        failed(hwnd);
                    }
                }
                Receipt::Retired => desktop(hwnd, Visibility::OwnerRetired),
                Receipt::Desktop(done) => {
                    let outcome = wait_for(done, || slow(hwnd));
                    if let Some(outcome) = outcome {
                        desktop(hwnd, outcome);
                    } else {
                        failed(hwnd);
                    }
                    // Unknown result (sender lost) is not permission to exit either.
                    restored &= matches!(
                        outcome,
                        Some(Visibility::Applied | Visibility::OwnerRetired)
                    );
                }
            }
        }
        restored
    }
}

fn wait_for<T>(done: Receiver<T>, slow: impl FnOnce()) -> Option<T> {
    match done.recv_timeout(Duration::from_secs(2)) {
        Ok(result) => Some(result),
        Err(RecvTimeoutError::Timeout) => {
            slow();
            // Do not call an entered, unreturned Win32 turn complete.
            done.recv().ok()
        }
        Err(RecvTimeoutError::Disconnected) => None,
    }
}
