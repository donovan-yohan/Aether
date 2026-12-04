//! Per-launch handshake between the packaged shell and an early WM child.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use color_eyre::eyre;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    EVENT_MODIFY_STATE, OpenEventW, OpenProcess, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_ACCESS_RIGHTS,
    SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::core::PCWSTR;

pub struct EarlyShell {
    parent: OwnedHandle,
    cancel: OwnedHandle,
    accept: OwnedHandle,
    ready: OwnedHandle,
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

fn event(tag: &str, name: &str, access: SYNCHRONIZATION_ACCESS_RIGHTS) -> eyre::Result<OwnedHandle> {
    let name: Vec<_> = format!(r"Local\AetherWmStartup-{tag}-{name}")
        .encode_utf16().chain(Some(0)).collect();
    let handle = unsafe { OpenEventW(access, false, PCWSTR(name.as_ptr()))? };
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

impl EarlyShell {
    pub fn open(value: &str) -> eyre::Result<Self> {
        let Some((parent, tag)) = value.split_once(':') else { eyre::bail!("invalid early shell grant") };
        eyre::ensure!(tag.len() == 36 && tag.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() }
        }), "invalid early shell tag");
        let pid = parent.parse::<u32>()?;
        eyre::ensure!(pid != 0, "missing early shell owner");
        let parent = unsafe { OwnedHandle::from_raw_handle(OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?.0) };
        let synchronize = SYNCHRONIZATION_ACCESS_RIGHTS(PROCESS_SYNCHRONIZE.0);
        let out = Self {
            parent,
            cancel: event(tag, "cancel", synchronize)?,
            accept: event(tag, "accept", synchronize)?,
            ready: event(tag, "ready", EVENT_MODIFY_STATE)?,
        };
        eyre::ensure!(out.pending(), "early shell grant is no longer active");
        Ok(out)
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

    // An anonymous event substitutes for the parent process's waitable exit
    // handle. The remaining objects and the production waiting code are real.
    fn make_event() -> OwnedHandle {
        let handle = unsafe { CreateEventW(None, true, false, PCWSTR::null()).unwrap() };
        unsafe { OwnedHandle::from_raw_handle(handle.0) }
    }

    fn check(action: impl FnOnce(HANDLE, HANDLE, HANDLE), adopted: bool) {
        let child = EarlyShell { parent: make_event(), ready: make_event(), accept: make_event(), cancel: make_event() };
        let ready = child.ready.try_clone().unwrap();
        let parent = child.parent.try_clone().unwrap();
        let accept = child.accept.try_clone().unwrap();
        let cancel = child.cancel.try_clone().unwrap();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || tx.send(child.wait_for_adoption()).unwrap());
        assert_eq!(unsafe { WaitForSingleObject(raw(&ready), 5000) }, WAIT_OBJECT_0);
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        action(raw(&parent), raw(&accept), raw(&cancel));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), adopted);
        worker.join().unwrap();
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
}
