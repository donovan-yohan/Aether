//! Native identity / small local wire shared by the one-shot CLI and the WM.
#![allow(dead_code)] // Each binary only uses its side of the protocol.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{FILETIME, HANDLE, WAIT_TIMEOUT};
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;
use windows::core::{PCWSTR, PWSTR};

pub const PREFIX: &str = "aether-open-floating-v1 ";
pub const HANDSHAKE: Duration = Duration::from_secs(2);
pub const LIFETIME: Duration = Duration::from_secs(90);

pub fn raw(h: &impl AsRawHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}

pub fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    let a: Vec<_> = a.as_os_str().encode_wide().collect();
    let b: Vec<_> = b.as_os_str().encode_wide().collect();
    unsafe { CompareStringOrdinal(&a, &b, true) == CSTR_EQUAL }
}

#[derive(PartialEq, Eq)]
pub struct FileId(u64, [u8; 16]);

pub fn file_id(h: HANDLE) -> Option<FileId> {
    let mut info = FILE_ID_INFO::default();
    unsafe {
        if GetFileType(h) != FILE_TYPE_DISK {
            return None;
        }
        GetFileInformationByHandleEx(
            h,
            FileIdInfo,
            std::ptr::from_mut(&mut info).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
        .ok()?;
    }
    (info.FileId.Identifier != [0; 16])
        .then_some(FileId(info.VolumeSerialNumber, info.FileId.Identifier))
}

pub fn final_path(h: HANDLE) -> Option<PathBuf> {
    let mut buf = vec![0; 32_768];
    let end = unsafe { GetFinalPathNameByHandleW(h, &mut buf, VOLUME_NAME_DOS) } as usize;
    let prefix = [92, 92, 63, 92]; // canonical local DOS path, not UNC / device / volume GUID
    if end <= 4 || end >= buf.len() || !buf.starts_with(&prefix) {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(&buf[4..end]));
    local_root(&path)?;
    Some(path)
}

fn local_root(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return None;
    };
    if parts.next()? != Component::RootDir {
        return None;
    }
    let root = PathBuf::from(format!("{}:\\", char::from(drive)));
    // 3 = DRIVE_FIXED. No network, removable, device-path or drive-relative inputs.
    (unsafe { GetDriveTypeW(PCWSTR(wide(root.as_os_str()).as_ptr())) } == 3).then_some(root)
}

pub struct PinnedExe {
    pub file: File,
    pub id: FileId,
    pub path: PathBuf,
    _parents: Vec<File>,
}

impl PinnedExe {
    pub fn open(path: &Path) -> Option<Self> {
        let root = local_root(path)?;
        if !path.extension()?.eq_ignore_ascii_case("exe") {
            return None;
        }
        // No traversal, ADS, ambiguous Win32 spelling, or reparse points. Pin each
        // ancestor against deletion/rename before resolving the next component.
        let components: Vec<_> = path.components().skip(2).collect();
        let mut current = root;
        let mut parents = Vec::new();
        for (i, component) in components.iter().enumerate() {
            let Component::Normal(name) = component else {
                return None;
            };
            let units: Vec<_> = name.encode_wide().collect();
            if units
                .iter()
                .any(|&c| c < 32 || matches!(c, 34 | 42 | 58 | 60 | 62 | 63 | 124))
                || units.last().is_none_or(|&c| matches!(c, 32 | 46))
            {
                return None;
            }
            current.push(name);
            let last = i + 1 == components.len();
            let f = OpenOptions::new()
                .read(true)
                .access_mode(if last {
                    0x8000_0000
                } else {
                    FILE_READ_ATTRIBUTES.0
                })
                .share_mode(if last {
                    FILE_SHARE_READ.0
                } else {
                    (FILE_SHARE_READ | FILE_SHARE_WRITE).0
                })
                .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).0)
                .open(&current)
                .ok()?;
            let meta = f.metadata().ok()?;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return None;
            }
            if last {
                if !meta.is_file() {
                    return None;
                }
                let canonical = final_path(raw(&f))?;
                if !same_path(&canonical, &current) {
                    return None;
                }
                let id = file_id(raw(&f))?;
                return Some(Self {
                    file: f,
                    id,
                    path: canonical,
                    _parents: parents,
                });
            }
            if !meta.is_dir() {
                return None;
            }
            parents.push(f);
        }
        None
    }
}

pub fn alive(h: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(raw(h), 0) == WAIT_TIMEOUT }
}

pub fn process(pid: u32, duplicate: bool) -> Option<OwnedHandle> {
    let mut access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
    if duplicate {
        access |= PROCESS_DUP_HANDLE;
    }
    if pid == 0 {
        return None;
    }
    let h = unsafe { OwnedHandle::from_raw_handle(OpenProcess(access, false, pid).ok()?.0) };
    alive(&h).then_some(h)
}

pub fn image(h: HANDLE) -> Option<PathBuf> {
    let mut buf = vec![0; 32_768];
    let mut n = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).ok()?;
    }
    Some(PathBuf::from(OsString::from_wide(buf.get(..n as usize)?)))
}

pub fn stamp(h: HANDLE) -> Option<u64> {
    let (mut birth, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe {
        GetProcessTimes(h, &mut birth, &mut exit, &mut kernel, &mut user).ok()?;
    }
    Some(as_u64(birth))
}

pub fn as_u64(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

fn token(h: HANDLE) -> Option<OwnedHandle> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(h, TOKEN_QUERY, &mut token).ok()?;
    }
    Some(unsafe { OwnedHandle::from_raw_handle(token.0) })
}

fn token_info(h: &OwnedHandle, class: TOKEN_INFORMATION_CLASS, out: &mut [usize]) -> Option<()> {
    let mut n = 0;
    unsafe {
        GetTokenInformation(
            raw(h),
            class,
            Some(out.as_mut_ptr().cast()),
            std::mem::size_of_val(out) as u32,
            &mut n,
        )
        .ok()
    }
}

fn medium_token(h: HANDLE) -> Option<OwnedHandle> {
    let token = token(h)?;
    let mut buffer = [0usize; 24];
    token_info(&token, TokenIntegrityLevel, &mut buffer)?;
    let label = unsafe { &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>() };
    let sid = label.Label.Sid;
    let rid = unsafe {
        *GetSidSubAuthority(
            sid,
            u32::from(*GetSidSubAuthorityCount(sid)).checked_sub(1)?,
        )
    };
    // Exact medium, not medium-plus/UIAccess, elevated, low or service.
    if rid != 0x2000 {
        return None;
    }
    buffer.fill(0);
    token_info(&token, TokenUIAccess, &mut buffer)?;
    if buffer[0] != 0 {
        return None;
    }
    Some(token)
}

pub fn same_medium_user(other: HANDLE) -> Option<()> {
    let own = medium_token(unsafe { GetCurrentProcess() })?;
    let other = medium_token(other)?;
    let mut a = [0usize; 24];
    let mut b = [0usize; 24];
    token_info(&own, TokenUser, &mut a)?;
    token_info(&other, TokenUser, &mut b)?;
    unsafe {
        EqualSid(
            (*a.as_ptr().cast::<TOKEN_USER>()).User.Sid,
            (*b.as_ptr().cast::<TOKEN_USER>()).User.Sid,
        )
        .ok()
    }
}

pub fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    unsafe {
        ProcessIdToSessionId(pid, &mut id).ok()?;
    }
    Some(id)
}

pub fn paired_peer(pipe: HANDLE, client: bool, sibling: &str) -> Option<(u32, OwnedHandle)> {
    let (mut pid, mut id) = (0, 0);
    unsafe {
        if client {
            GetNamedPipeClientProcessId(pipe, &mut pid).ok()?;
            GetNamedPipeClientSessionId(pipe, &mut id).ok()?;
        } else {
            GetNamedPipeServerProcessId(pipe, &mut pid).ok()?;
            GetNamedPipeServerSessionId(pipe, &mut id).ok()?;
        }
    }
    if session(pid)? != id || session(std::process::id())? != id {
        return None;
    }
    let peer = process(pid, client)?;
    same_medium_user(raw(&peer))?;
    let own = image(unsafe { GetCurrentProcess() })?;
    let expected = PinnedExe::open(&own.parent()?.join(sibling))?;
    let actual = PinnedExe::open(&image(raw(&peer))?)?;
    (same_path(&expected.path, &actual.path) && expected.id == actual.id && alive(&peer))
        .then_some((pid, peer))
}

pub fn read_line(pipe: HANDLE, until: Instant) -> Option<String> {
    let mut buffer = [0u8; 128];
    let mut end = 0;
    while Instant::now() < until && end < buffer.len() {
        let mut available = 0;
        unsafe {
            PeekNamedPipe(pipe, None, 0, None, Some(&mut available), None).ok()?;
        }
        if available == 0 {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let mut n = 0;
        let count = (available as usize).min(buffer.len() - end);
        unsafe {
            ReadFile(
                pipe,
                Some(&mut buffer[end..end + count]),
                Some(&mut n),
                None,
            )
            .ok()?;
        }
        if n == 0 {
            return None;
        }
        end += n as usize;
        if buffer[..end].contains(&b'\n') {
            return std::str::from_utf8(&buffer[..end])
                .ok()?
                .strip_suffix('\n')
                .filter(|value| !value.contains('\n'))
                .map(str::to_owned);
        }
    }
    None
}

pub fn write_line(pipe: HANDLE, line: &[u8]) -> bool {
    let mut n = 0;
    // Both ends set PIPE_NOWAIT. A short write is not a grant or receipt.
    (unsafe { WriteFile(pipe, Some(line), Some(&mut n), None) }).is_ok() && n as usize == line.len()
}

pub fn nowait(pipe: HANDLE) -> Option<()> {
    unsafe { SetNamedPipeHandleState(pipe, Some(&PIPE_NOWAIT), None, None).ok() }
}

pub fn handle_number(text: &str) -> Option<HANDLE> {
    let value = text.parse::<usize>().ok()?;
    (value != 0 && value <= isize::MAX as usize && text == value.to_string())
        .then_some(HANDLE(value as _))
}
