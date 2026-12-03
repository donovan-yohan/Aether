use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::Instant;

use color_eyre::eyre::{self, OptionExt, bail};
use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::Storage::FileSystem::{
    GetBinaryTypeW, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS,
    FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SIGDN_FILESYSPATH, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{PCWSTR, w};

#[path = "../../open_floating_native.rs"]
mod native;
use native::*;

struct Apartment;
impl Apartment {
    fn initialize() -> windows::core::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn choose_executable() -> windows::core::Result<Option<PathBuf>> {
    let _apartment = Apartment::initialize()?;
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_FORCEFILESYSTEM
                | FOS_FILEMUSTEXIST
                | FOS_PATHMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_NODEREFERENCELINKS,
        )?;
        dialog.SetTitle(w!("Open Floating"))?;
        dialog.SetOkButtonLabel(w!("Open Floating"))?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: w!("Windows executables"),
            pszSpec: w!("*.exe"),
        }])?;
        match dialog.Show(None) {
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            other => other?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        // Copy native UTF-16 without narrowing it through a UTF-8 command line.
        let path = PathBuf::from(std::ffi::OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path))
    }
}

fn open_selected<E>(
    pick: impl FnOnce() -> Result<Option<PathBuf>, E>,
    open: impl FnOnce(&Path) -> Result<(), E>,
) -> Result<(), E> {
    if let Some(path) = pick()? {
        return open(&path);
    }
    Ok(())
}

pub fn wait_for_chooser_parent(mut input: impl std::io::Read) -> std::io::Result<()> {
    // The WM closes its sole pipe writer after attempting the foreground grant.
    if input.read(&mut [0])? == 0 {
        Ok(())
    } else {
        Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "unexpected chooser handoff"))
    }
}

pub fn run_chooser() -> eyre::Result<()> {
    let result = open_selected(
        || choose_executable().map_err(|error| eyre::eyre!("Not launched: {error}")),
        run,
    );
    if let Err(error) = &result {
        let message = wide(std::ffi::OsStr::new(&error.to_string()));
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(message.as_ptr()),
                w!("Open Floating"),
                MB_OK | MB_ICONERROR,
            )
        };
    }
    result
}

pub fn run(path: &Path) -> eyre::Result<()> {
    let image = PinnedExe::open(path).ok_or_eyre(
        "Not launched: supply a full local path to a regular .exe (no aliases or links)",
    )?;
    let name = wide(image.path.as_os_str());
    let mut binary = 0;
    if unsafe { GetBinaryTypeW(PCWSTR(name.as_ptr()), &mut binary) }.is_err()
        || !matches!(binary, 0 | 6)
    {
        bail!("Not launched: Windows did not identify a supported Win32 executable");
    }
    let dir = wide(
        image
            .path
            .parent()
            .expect("pinned executable parent")
            .as_os_str(),
    );
    let _apartment = Apartment::initialize()
        .map_err(|_| eyre::eyre!("Not launched: Windows Shell initialization failed"))?;

    // The endpoint is routing, not authority. CreateFile performs one non-waiting
    // connect; never WaitNamedPipe or retry against a different instance.
    let runtime = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| std::env::temp_dir().to_string_lossy().into_owned())
        .trim_end_matches(['\\', '/'])
        .replace('\\', "/");
    let instance = std::env::var("HYPRLAND_INSTANCE_SIGNATURE")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "aether".into());
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags((SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION).0)
        .open(format!(r"\\.\pipe\{runtime}/hypr/{instance}/.socket.sock"))
        .map_err(|_| eyre::eyre!("Not launched: AetherWM placement pipe is unavailable"))?;
    let pipe = raw(&pipe);
    let (_, server) = paired_peer(pipe, false, "aetherwm.exe").ok_or_eyre(
        "Not launched: AetherWM is not the adjacent, same-user, same-session medium-integrity peer",
    )?;
    let until = Instant::now() + HANDSHAKE;
    let request = format!("{PREFIX}{}\n", raw(&image.file).0 as usize);
    if nowait(pipe).is_none()
        || !write_line(pipe, request.as_bytes())
        || read_line(pipe, until).as_deref() != Some("reserved")
        || !alive(&server)
    {
        bail!(
            "Not launched: AetherWM did not grant one-shot placement (unavailable, paused, or busy)"
        );
    }
    let expires = Instant::now() + LIFETIME;

    // Only this explicit command invokes native Shell open. Never pass arguments,
    // suppress consent/zone checks, ask for foreground permission, or retry.
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("open"),
        lpFile: PCWSTR(name.as_ptr()),
        lpDirectory: PCWSTR(dir.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let outcome = unsafe { ShellExecuteExW(&mut launch) };
    let child = (!launch.hProcess.is_invalid())
        .then(|| unsafe { OwnedHandle::from_raw_handle(launch.hProcess.0) });
    if let Err(error) = outcome {
        if child.is_none() {
            if error.code() == ERROR_CANCELLED.to_hresult() {
                bail!("Not launched: Windows cancelled Open");
            }
            if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND]
                .iter()
                .any(|e| e.to_hresult() == error.code())
            {
                bail!("Not launched: Windows could not find the executable");
            }
        }
        bail!(
            "Open floating unconfirmed after dispatch: Windows Open returned {error}. No retry was made"
        );
    }
    let Some(child) = child else {
        bail!(
            "Open floating unconfirmed after dispatch: Windows returned no new process. No retry was made"
        );
    };
    let result = format!("child {}\n", raw(&child).0 as usize);
    if !write_line(pipe, result.as_bytes())
        || read_line(pipe, expires).as_deref() != Some("floated")
    {
        bail!(
            "Open floating unconfirmed after dispatch: no eligible new floating window was confirmed. No retry was made"
        );
    }
    println!("Opened floating");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooser_parent_handoff_accepts_eof_only() {
        assert!(wait_for_chooser_parent(&b""[..]).is_ok());
        assert!(wait_for_chooser_parent(&b"unexpected"[..]).is_err());
    }

    #[test]
    fn cancelling_selection_has_no_dispatch() {
        assert_eq!(
            open_selected(|| Ok::<_, &str>(None), |_| panic!("cancel launched")),
            Ok(())
        );
    }

    #[test]
    fn chooser_error_has_no_dispatch() {
        assert_eq!(
            open_selected(|| Err("chooser failed"), |_| panic!("error launched")),
            Err("chooser failed")
        );
    }

    #[test]
    fn selected_path_is_unchanged_and_unconfirmed_launch_is_not_retried() {
        let expected = Path::new(r"C:\Some folder & tools\地図 (42).exe");
        for outcome in [Ok(()), Err("unconfirmed")] {
            let mut count = 0;
            let result = open_selected(
                || Ok(Some(expected.to_owned())),
                |actual| {
                    count += 1;
                    assert_eq!(actual, expected);
                    outcome
                },
            );
            assert_eq!(result, outcome);
            assert_eq!(count, 1);
        }
    }
}
