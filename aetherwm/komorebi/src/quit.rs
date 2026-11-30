//! Quit has one owner: the main thread. Ingress only publishes a request.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Stop { ignore_restore: bool },
    CtrlC,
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
            Self::Stop { .. } => 0,
            Self::CtrlC => 130,
        }
    }
}

static REQUEST: OnceLock<Request> = OnceLock::new();
static FINAL_VISIBILITY: AtomicBool = AtomicBool::new(false);

pub fn request(request: Request) {
    let _ = REQUEST.set(request);
}

pub(crate) fn requested() -> bool {
    REQUEST.get().is_some()
}

pub fn wait() -> Request {
    *REQUEST.wait()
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
    FINAL_VISIBILITY.store(false, Ordering::Release);
}

#[derive(Default)]
pub(crate) struct Restores(Vec<(isize, Receiver<()>)>);

impl Restores {
    // Only track HWNDs for which we actually reserved a final visibility turn.
    pub(crate) fn track(&mut self, hwnd: isize) {
        self.0.push((hwnd, crate::placement_lane::completion(hwnd)));
    }

    pub(crate) fn settle(self, slow: impl Fn(isize), failed: impl Fn(isize)) {
        for (hwnd, done) in self.0 {
            let result = match done.recv_timeout(Duration::from_secs(2)) {
                Ok(()) => continue,
                Err(RecvTimeoutError::Timeout) => {
                    slow(hwnd);
                    // Normal quit deliberately stays open for an unsettled target.
                    // A forced termination can still abandon native work. Do not
                    // time out and call an admitted (or entered) restore finished.
                    done.recv()
                }
                Err(RecvTimeoutError::Disconnected) => {
                    failed(hwnd);
                    continue;
                }
            };
            if result.is_err() {
                failed(hwnd);
            }
        }
    }
}
