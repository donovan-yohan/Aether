//! The platform-independent wire admission and focus/cleanup policy for one launcher lease.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

// v3 could publish completion before closing the shell job. Do not pair it with v4.
pub(crate) const REQUEST_PREFIX: &str = "aether-launch-v4 ";

/// Admission counts pending kernel custody, not launched apps. Quit closes ingress before
/// draining; an already-admitted worker can settle even while the exit owner waits.
pub(super) struct CreationAdmissions {
    state: Mutex<(bool, usize)>,
    settled: Condvar,
}

impl CreationAdmissions {
    pub(super) const fn new() -> Self {
        Self {
            state: Mutex::new((false, 0)),
            settled: Condvar::new(),
        }
    }

    pub(super) fn enter(&self, quitting: impl FnOnce() -> bool) -> Option<CreationAdmission<'_>> {
        let mut state = self.state.lock().unwrap();
        if state.0 || quitting() {
            return None;
        }
        state.1 += 1;
        Some(CreationAdmission(self))
    }

    pub(super) fn close_and_wait(&self, slow: impl FnOnce()) {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        let (state, timeout) = self
            .settled
            .wait_timeout_while(state, Duration::from_secs(2), |s| s.1 != 0)
            .unwrap();
        if timeout.timed_out() && state.1 != 0 {
            drop(state);
            slow();
            let state = self.state.lock().unwrap();
            drop(self.settled.wait_while(state, |s| s.1 != 0).unwrap());
        }
    }
}

pub(super) struct CreationAdmission<'a>(&'a CreationAdmissions);

impl Drop for CreationAdmission<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.1 -= 1;
        if state.1 == 0 {
            self.0.settled.notify_all();
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Request {
    pub monitor: isize,
    pub click_tick: u64,
    pub device: String,
    pub job: isize,
    pub done: isize,
}

pub(super) fn request(line: &str) -> Option<Request> {
    request_fields(line.strip_prefix(REQUEST_PREFIX)?)
}

pub(crate) const OPEN_PREFIX: &str = "aether-open-v1 ";
pub(super) fn open_request(line: &str) -> Option<(isize, Request)> {
    let (foreground, rest) = line.strip_prefix(OPEN_PREFIX)?.split_once(' ')?;
    Some((positive_handle(foreground)?, request_fields(rest)?))
}

fn request_fields(rest: &str) -> Option<Request> {
    let mut fields = rest.strip_suffix('\n')?.split(' ');
    let monitor = parse_handle(fields.next()?)?;
    let click_tick = positive_decimal(fields.next()?)?;
    let encoded = fields.next()?;
    if !(2..=1024).contains(&encoded.len())
        || encoded.len() % 2 != 0
        || !encoded.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    let bytes: Option<Vec<_>> = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).ok())
        .collect();
    let device = String::from_utf8(bytes?).ok()?;
    if !device.starts_with(r"\\?\") || device.chars().any(char::is_control) {
        return None;
    }
    let result = Request {
        monitor,
        click_tick,
        device,
        job: positive_handle(fields.next()?)?,
        done: positive_handle(fields.next()?)?,
    };
    (result.job != result.done && fields.next().is_none()).then_some(result)
}

pub(super) fn fresh_click(click: u64, now: u64, last_navigation: u64) -> bool {
    last_navigation < click && now.checked_sub(click).is_some_and(|age| age <= 1500)
}

fn positive_decimal(text: &str) -> Option<u64> {
    if !text.bytes().all(|c| c.is_ascii_digit()) || text.starts_with('0') {
        return None;
    }
    let value: u64 = text.parse().ok()?;
    (value != 0).then_some(value)
}

pub(super) fn parse_handle(text: &str) -> Option<isize> {
    if text.is_empty()
        || text.len() > 16
        || text.starts_with('0')
        || !text.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    usize::from_str_radix(text, 16).ok().map(|v| v as isize)
}

fn positive_handle(text: &str) -> Option<isize> {
    parse_handle(text).filter(|&handle| handle > 0)
}

pub(super) fn prepared_handles(line: &str) -> Option<(isize, isize)> {
    let (process, thread) = line
        .strip_suffix('\n')?
        .strip_prefix("prepared ")?
        .split_once(' ')?;
    let (process, thread) = (positive_handle(process)?, positive_handle(thread)?);
    (process != thread).then_some((process, thread))
}

/// A handoff message is a fixed token or two prepared handles, never batched commands.
#[derive(Default)]
pub(super) struct HandoffLine(Vec<u8>);

impl HandoffLine {
    pub(super) const LIMIT: usize = 43;

    pub(super) fn append(&mut self, chunk: &[u8]) -> Result<Option<&str>, ()> {
        if self.0.len() + chunk.len() > Self::LIMIT || self.0.contains(&b'\n') {
            return Err(());
        }
        self.0.extend_from_slice(chunk);
        match self.0.iter().position(|&b| b == b'\n') {
            None if self.0.len() < Self::LIMIT => Ok(None),
            Some(i) if i + 1 == self.0.len() => {
                std::str::from_utf8(&self.0).map(Some).map_err(|_| ())
            }
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NativeForeground {
    OwnedWorkspace,
    ShellDesktop,
    NoForegroundAfterExit,
    Unrelated,
}

pub(super) fn initial_placement_may_route(
    known: Option<(usize, usize)>,
    destination: (usize, usize),
) -> bool {
    known.is_none_or(|placement| placement == destination)
}

pub(super) fn native_restore_allowed(
    selected: isize,
    actual: isize,
    foreground: NativeForeground,
) -> bool {
    selected != 0 && selected == actual && foreground != NativeForeground::Unrelated
}

/// A transient launcher/splash is not an exit authority. Require a stable exact managed HWND.
#[derive(Default)]
pub(super) struct StartupWitness(Option<(isize, Instant)>);

impl StartupWitness {
    pub(super) fn sample(&mut self, visible_owned_window: Option<isize>, now: Instant) -> bool {
        match (self.0, visible_owned_window) {
            (Some((previous, since)), Some(hwnd)) if previous == hwnd => {
                now.saturating_duration_since(since) >= Duration::from_millis(250)
            }
            (_, window) => {
                self.0 = window.map(|hwnd| (hwnd, now));
                false
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Location {
    pub monitor: isize,
    pub workspace: u64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Lease {
    pub temporary: Location,
    pub origin: Location,
    pub navigation: u64,
}

impl Lease {
    pub(super) fn still_current(self, focused: Option<Location>, navigation: u64) -> bool {
        focused == Some(self.temporary) && navigation == self.navigation
    }

    pub(super) fn may_restore(
        self,
        focused: Option<Location>,
        navigation: u64,
        origin: Option<Location>,
        foreign_contents: bool,
    ) -> bool {
        self.still_current(focused, navigation) && origin == Some(self.origin) && !foreign_contents
    }

    pub(super) fn may_remove(
        self,
        candidate: Option<Location>,
        visible: bool,
        empty: bool,
        tail: bool,
    ) -> bool {
        candidate == Some(self.temporary) && !visible && empty && tail
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_initial_placement_ignores_wrong_native_geometry_but_not_other_membership() {
        let destination = (1, 4);
        assert!(initial_placement_may_route(None, destination));
        assert!(initial_placement_may_route(Some(destination), destination));
        assert!(!initial_placement_may_route(Some((0, 4)), destination));
        assert!(!initial_placement_may_route(Some((1, 3)), destination));
    }

    #[test]
    fn quit_closes_creation_ingress_and_waits_for_each_admitted_exact_custodian() {
        use std::sync::mpsc::{self, TryRecvError};

        let admissions = CreationAdmissions::new();
        assert!(admissions.enter(|| true).is_none());
        std::thread::scope(|scope| {
            let first = admissions.enter(|| false).unwrap();
            let last = admissions.enter(|| false).unwrap();
            let (send, done) = mpsc::channel();
            let admissions = &admissions;
            scope.spawn(move || {
                admissions.close_and_wait(|| {});
                send.send(()).unwrap();
            });
            let deadline = Instant::now() + Duration::from_secs(1);
            while !admissions.state.lock().unwrap().0 {
                assert!(Instant::now() < deadline, "quit never closed ingress");
                std::thread::yield_now();
            }
            assert!(admissions.enter(|| false).is_none());
            assert_eq!(done.try_recv(), Err(TryRecvError::Empty));
            drop(first);
            assert_eq!(done.try_recv(), Err(TryRecvError::Empty));
            drop(last);
            done.recv_timeout(Duration::from_secs(1)).unwrap();
        });
    }

    const TEMP: Location = Location {
        monitor: 11,
        workspace: 102,
    };
    const ORIGIN: Location = Location {
        monitor: 11,
        workspace: 101,
    };
    const LEASE: Lease = Lease {
        temporary: TEMP,
        origin: ORIGIN,
        navigation: 5,
    };

    const SCREEN_HEX: &str = "5c5c3f5c444953504c41592344454d4f23494e5354414e4345237b475549447d";
    const SCREEN: &str = r"\\?\DISPLAY#DEMO#INSTANCE#{GUID}";

    #[test]
    fn accepts_only_versioned_typed_requests_without_executable_payloads() {
        assert_eq!(
            request(&format!("aether-launch-v4 ff 37 {SCREEN_HEX} 18 1c\n")),
            Some(Request {
                monitor: 255,
                click_tick: 37,
                device: SCREEN.into(),
                job: 0x18,
                done: 0x1c,
            })
        );
        for invalid in [
            format!("aether-launch-v4 0 37 {SCREEN_HEX} 18 1c\n"),
            format!("aether-launch-v4 a0 +37 {SCREEN_HEX} 18 1c\n"),
            format!("aether-launch-v4 a0 37 {SCREEN_HEX} 18 1c"),
            format!("aether-launch-v4 a0 37 {SCREEN_HEX} 18 1c cmd.exe\n"),
            format!("aether-launch-v4 a0 37 {SCREEN_HEX} 18 1c\nexec"),
            format!("aether-launch-v4 a0 37 {SCREEN_HEX}00 18 1c\n"),
            format!("aether-launch-v4 a0 37 {SCREEN_HEX}z 18 1c\n"),
            format!("aether-launch-v4 a0 37 {SCREEN_HEX} 18 18\n"),
            format!("aether-launch-v4 a0 37 {SCREEN_HEX} ffffffffffffffff 1c\n"),
            format!("aether-launch-v2 ff 37 {SCREEN_HEX}\n"),
            format!("aether-launch-v3 ff 37 {SCREEN_HEX} 18 1c\n"), // old receipt did not prove job close
            "aether-launch-v4 ff 37\n".into(),
        ] {
            assert_eq!(request(&invalid), None, "{invalid:?}");
        }
        for invalid in [
            "",
            "0",
            "0x1",
            "000001",
            "+1",
            "a\n",
            "gh",
            "10000000000000000",
        ] {
            assert_eq!(parse_handle(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn expired_or_pre_navigation_click_cannot_arm_a_later_view() {
        assert!(fresh_click(500, 500, 499));
        assert!(fresh_click(500, 2000, 499));
        assert!(!fresh_click(500, 2001, 499));
        assert!(!fresh_click(500, 500, 500));
        assert!(!fresh_click(500, 540, 530));
        assert!(!fresh_click(550, 540, 499));
    }

    #[test]
    fn transient_or_changed_hwnd_never_confirms_startup_but_a_stable_owned_window_does() {
        let now = Instant::now();
        let mut witness = StartupWitness::default();
        assert!(!witness.sample(Some(10), now));
        assert!(!witness.sample(None, now + Duration::from_millis(100)));
        assert!(!witness.sample(None, now + Duration::from_millis(700)));
        assert!(!witness.sample(Some(10), now + Duration::from_millis(800)));
        assert!(!witness.sample(Some(11), now + Duration::from_millis(1100)));
        assert!(!witness.sample(Some(11), now + Duration::from_millis(1349)));
        assert!(witness.sample(Some(11), now + Duration::from_millis(1350)));
    }

    #[test]
    fn exact_current_lease_can_restore_only_its_actual_origin() {
        assert!(LEASE.may_restore(Some(TEMP), 5, Some(ORIGIN), false));
        assert!(!LEASE.may_restore(Some(TEMP), 5, Some(ORIGIN), true));
        assert!(!LEASE.may_restore(Some(TEMP), 5, None, false));
        assert!(!LEASE.may_restore(
            Some(TEMP),
            5,
            Some(Location {
                workspace: 999,
                ..ORIGIN
            }),
            false
        ));
    }

    #[test]
    fn pending_foreground_change_vetoes_even_with_an_unchanged_wm_snapshot() {
        let restore = |monitor, foreground| {
            LEASE.may_restore(Some(TEMP), 5, Some(ORIGIN), false)
                && native_restore_allowed(TEMP.monitor, monitor, foreground)
        };
        assert!(restore(11, NativeForeground::OwnedWorkspace));
        assert!(restore(11, NativeForeground::ShellDesktop));
        assert!(restore(11, NativeForeground::NoForegroundAfterExit));
        assert!(!restore(11, NativeForeground::Unrelated));
        assert!(!restore(22, NativeForeground::ShellDesktop));
        assert!(!restore(22, NativeForeground::OwnedWorkspace));
        assert!(!restore(22, NativeForeground::NoForegroundAfterExit));
        assert!(!restore(0, NativeForeground::Unrelated));
    }

    #[test]
    fn navigation_away_and_back_or_stale_monitor_or_overlapping_lease_never_restore() {
        assert!(!LEASE.may_restore(Some(ORIGIN), 5, Some(ORIGIN), false));
        assert!(!LEASE.may_restore(Some(TEMP), 7, Some(ORIGIN), false));
        assert!(!LEASE.may_restore(
            Some(Location {
                monitor: 22,
                ..TEMP
            }),
            5,
            Some(ORIGIN),
            false
        ));
        assert!(!LEASE.may_restore(
            Some(Location {
                workspace: 103,
                ..TEMP
            }),
            5,
            Some(ORIGIN),
            false
        ));
    }

    #[test]
    fn cleanup_only_removes_exact_empty_inactive_tail_without_shifting_user_slots() {
        assert!(LEASE.may_remove(Some(TEMP), false, true, true));
        assert!(!LEASE.may_remove(Some(TEMP), true, true, true));
        assert!(!LEASE.may_remove(Some(TEMP), false, false, true));
        assert!(!LEASE.may_remove(Some(TEMP), false, true, false));
        assert!(!LEASE.may_remove(
            Some(Location {
                workspace: 103,
                ..TEMP
            }),
            false,
            true,
            true
        ));
        assert!(!LEASE.may_remove(None, false, true, true));
    }

    #[test]
    fn rejects_pipelined_or_overlong_handoffs() {
        for chunk in [
            b"prepare\n123\n".as_slice(),
            b"prepared fffffffffffffffff fffffffffffffffff\n",
            b"prepared fffffffffffffffff fffffffffffffffff",
            b"\xff\n",
        ] {
            assert_eq!(HandoffLine::default().append(chunk), Err(()));
        }
        let mut line = HandoffLine::default();
        assert_eq!(line.append(b"fff"), Ok(None));
        assert_eq!(line.append(b"f\n"), Ok(Some("ffff\n")));
        assert_eq!(line.append(b"prepare\n"), Err(()));
    }

    #[cfg(unix)]
    #[test]
    fn isolated_socket_carries_fragmented_prepared_handles_before_release() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::os::unix::net::UnixStream;
        let (client, server) = UnixStream::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let sender = std::thread::spawn(move || {
            let mut client = BufReader::new(client);
            writeln!(
                client.get_mut(),
                "aether-launch-v4 ff 37 {SCREEN_HEX} 18 1c"
            )
            .unwrap();
            let mut line = String::new();
            client.read_line(&mut line).unwrap();
            assert_eq!(line, "observed\n");
            client.get_mut().write_all(b"prepared b123 c234\n").unwrap();
            line.clear();
            client.read_line(&mut line).unwrap();
            assert_eq!(line, "commit\n");
            client.get_mut().write_all(b"release\n").unwrap();
        });
        let mut server = BufReader::new(server);
        let mut initial = String::new();
        server.read_line(&mut initial).unwrap();
        assert_eq!(
            request(&initial),
            Some(Request {
                monitor: 255,
                click_tick: 37,
                device: SCREEN.into(),
                job: 0x18,
                done: 0x1c,
            })
        );
        server.get_mut().write_all(b"observed\n").unwrap();
        let mut frame = HandoffLine::default();
        let mut byte = [0];
        loop {
            server.read_exact(&mut byte).unwrap();
            if let Some(value) = frame.append(&byte).unwrap() {
                assert_eq!(prepared_handles(value), Some((0xb123, 0xc234)));
                break;
            }
        }
        for invalid in [
            "release\n",
            "b123\n",
            "prepared b123\n",
            "prepared 0 c234\n",
            "prepared b123 b123\n",
            "prepared b123 ffffffffffffffff\n",
            "prepared b123 cmd.exe\n",
        ] {
            assert_eq!(prepared_handles(invalid), None);
        }
        server.get_mut().write_all(b"commit\n").unwrap();
        let mut final_line = String::new();
        server.read_line(&mut final_line).unwrap();
        assert_eq!(final_line, "release\n");
        sender.join().unwrap();
    }
}
