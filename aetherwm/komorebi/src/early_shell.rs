//! Per-launch handshake between the packaged shell and an early WM child.
use color_eyre::eyre;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use windows::Win32::Foundation::{
    GetHandleInformation, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows::Win32::System::Threading::{SetEvent, WaitForMultipleObjects, WaitForSingleObject};

pub struct EarlyShell {
    parent: OwnedHandle,
    cancel: OwnedHandle,
    accept: OwnedHandle,
    ready: OwnedHandle,
    marker: Arc<OwnedHandle>,
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

impl EarlyShell {
    pub fn open(value: &str) -> eyre::Result<Self> {
        let values = value.split(',').map(str::parse::<usize>).collect::<Result<Vec<_>, _>>()?;
        eyre::ensure!(values.len() == 5 && values.iter().enumerate().all(|(idx, v)| {
            *v != 0 && *v <= isize::MAX as usize && !values[..idx].contains(v)
        }), "invalid early shell handles");
        let mut handles = Vec::with_capacity(5);
        for value in values {
            let handle = HANDLE(value as *mut _);
            let mut flags = 0;
            unsafe { GetHandleInformation(handle, &mut flags)? };
            eyre::ensure!(flags & HANDLE_FLAG_INHERIT.0 != 0, "early shell handle was not inherited");
            unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))? };
            handles.push(unsafe { OwnedHandle::from_raw_handle(handle.0) });
        }
        let mut handles = handles.into_iter();
        let out = Self {
            parent: handles.next().unwrap(),
            cancel: handles.next().unwrap(),
            accept: handles.next().unwrap(),
            ready: handles.next().unwrap(),
            marker: Arc::new(handles.next().unwrap()),
        };
        eyre::ensure!(out.pending(), "early shell grant is no longer active");
        Ok(out)
    }

    // A replacement shell must not treat a still-restoring child as permanent.
    // Retain this reference in main until the shutdown transaction settles.
    pub fn process_marker(&self) -> Arc<OwnedHandle> {
        Arc::clone(&self.marker)
    }

    pub fn pending(&self) -> bool {
        let result = unsafe { WaitForMultipleObjects(&[raw(&self.cancel), raw(&self.parent), raw(&self.accept)], false, 0) };
        result == WAIT_TIMEOUT
    }

    fn wait_for_adoption(&self) -> bool {
        if !self.pending() || unsafe { SetEvent(raw(&self.ready)).is_err() } {
            return false;
        }
        // Explicit cancellation wins over acceptance. Once adopted, the WM has
        // its ordinary lifetime and is no longer tied to this shell process.
        let result = unsafe { WaitForMultipleObjects(&[raw(&self.cancel), raw(&self.accept), raw(&self.parent)], false, u32::MAX) };
        result.0 == WAIT_OBJECT_0.0 + 1 && unsafe { WaitForSingleObject(raw(&self.cancel), 0) } == WAIT_TIMEOUT
            && unsafe { SetEvent(raw(&self.marker)).is_ok() }
    }

    pub fn publish(self, commands: Vec<String>) {
        std::thread::spawn(move || {
            if self.wait_for_adoption() {
                if crate::quit::requested() { return; }
                for command in commands { crate::hypr::binds::exec(&command); }
            } else {
                crate::quit::request(crate::quit::Request::EarlyShellCancelled);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::Win32::System::Threading::CreateEventW;
    use windows::core::PCWSTR;

    // An anonymous event substitutes for the parent process's waitable exit
    // handle. The remaining objects and the production waiting code are real.
    fn make_event() -> OwnedHandle {
        let handle = unsafe { CreateEventW(None, true, false, PCWSTR::null()).unwrap() };
        unsafe { OwnedHandle::from_raw_handle(handle.0) }
    }

    fn check(action: impl FnOnce(HANDLE, HANDLE, HANDLE), adopted: bool) {
        let child = EarlyShell { parent: make_event(), ready: make_event(), accept: make_event(), cancel: make_event(), marker: Arc::new(make_event()) };
        let ready = child.ready.try_clone().unwrap();
        let parent = child.parent.try_clone().unwrap();
        let accept = child.accept.try_clone().unwrap();
        let cancel = child.cancel.try_clone().unwrap();
        let process_marker = child.process_marker();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || tx.send(child.wait_for_adoption()).unwrap());
        assert_eq!(unsafe { WaitForSingleObject(raw(&ready), 5000) }, WAIT_OBJECT_0);
        assert_eq!(unsafe { WaitForSingleObject(raw(&process_marker), 0) }, WAIT_TIMEOUT);
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        action(raw(&parent), raw(&accept), raw(&cancel));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), adopted);
        worker.join().unwrap();
        // On cancellation the main process retains an unsignalled marker until
        // restoration settles; only acceptance signals permanence.
        assert_eq!(unsafe { WaitForSingleObject(raw(&process_marker), 0) },
                   if adopted { WAIT_OBJECT_0 } else { WAIT_TIMEOUT });
    }

    #[test]
    fn ready_is_not_acceptance() {
        check(|_, accept, _| unsafe { SetEvent(accept).unwrap() }, true);
    }

    #[test]
    fn cancellation_discards_the_startup_commands() {
        check(|_, _, cancel| unsafe { SetEvent(cancel).unwrap() }, false);
    }

    #[test]
    fn lost_shell_discards_the_startup_commands() {
        check(|parent, _, _| unsafe { SetEvent(parent).unwrap() }, false);
    }

    #[test]
    fn arbitrary_command_line_handles_are_refused() {
        let handles = (0..5).map(|_| make_event()).collect::<Vec<_>>();
        let value = handles.iter().map(|h| (h.as_raw_handle() as usize).to_string()).collect::<Vec<_>>().join(",");
        assert!(EarlyShell::open(&value).is_err());
        assert!(EarlyShell::open("1,1,2,3,4").is_err());
    }
}
