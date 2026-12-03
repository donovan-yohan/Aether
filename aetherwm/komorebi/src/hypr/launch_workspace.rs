//! Launcher-only handshake on the Hypr request pipe. AetherWM never receives an executable or
//! command line. Its only execution authority is release of the exact admitted suspended child.

#[path = "launch_workspace_policy.rs"]
mod policy;
#[path = "launcher_open.rs"]
mod launcher_open;
pub(super) use policy::{OPEN_PREFIX, REQUEST_PREFIX};
use policy::{HandoffLine, Lease, Location, NativeForeground, StartupWitness};

use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows::Win32::Foundation::{
    DUPLICATE_HANDLE_OPTIONS, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_CANCELLED, FILETIME,
    HANDLE, HWND, POINT, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows::Win32::Graphics::Gdi::{
    DISPLAY_DEVICE_ACTIVE, DISPLAY_DEVICEW, EnumDisplayDevicesW, HMONITOR, MONITOR_DEFAULTTONULL,
    MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::Security::{
    EqualSid, GetTokenInformation, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::ReadFile;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
};
use windows::Win32::System::Pipes::{
    GetNamedPipeClientProcessId, GetNamedPipeClientSessionId, PIPE_NOWAIT, PeekNamedPipe,
    SetNamedPipeHandleState,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessId, GetProcessIdOfThread, GetProcessTimes, OpenProcess,
    OpenProcessToken, PROCESS_DUP_HANDLE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, ResetEvent, ResumeThread, TerminateProcess,
    WaitForMultipleObjects, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EDD_GET_DEVICE_INTERFACE_NAME, GA_ROOT, GW_OWNER, GetAncestor, GetCursorPos,
    GetForegroundWindow, GetShellWindow, GetWindow, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

use super::ipc::{IDS_PER_MONITOR, workspace_id, write_all};
use crate::WindowManager;
use crate::monitor::Monitor;
use crate::windows_api::WindowsApi;
use crate::workspace::Workspace;

const PREPARE: Duration = Duration::from_secs(2);
const SHOW_DEADLINE: Duration = Duration::from_secs(8);
const NEVER: u32 = u32::MAX;
static NAVIGATION: Mutex<Navigation> = Mutex::new(Navigation {
    generation: 0,
    last_change: 0,
    previous: None,
});
static ACTIVE: Mutex<Vec<Running>> = Mutex::new(Vec::new());
static CREATION: policy::CreationAdmissions = policy::CreationAdmissions::new();

pub fn settle_creation_for_quit() {
    // Wait only for admitted creation custody, not for released apps or visibility lanes.
    CREATION
        .close_and_wait(|| tracing::warn!("quit is still waiting for launcher creation custody"));
}

pub(crate) struct Retirement {
    lease: Lease,
    device: Arc<str>,
    owned: Option<(u32, Arc<OwnedHandle>)>,
}

fn retirement_channel() -> &'static (
    crossbeam_channel::Sender<Retirement>,
    crossbeam_channel::Receiver<Retirement>,
) {
    static CHANNEL: OnceLock<(
        crossbeam_channel::Sender<Retirement>,
        crossbeam_channel::Receiver<Retirement>,
    )> = OnceLock::new();
    CHANNEL.get_or_init(crossbeam_channel::unbounded)
}

fn retirement_sender() -> &'static crossbeam_channel::Sender<Retirement> {
    &retirement_channel().0
}

pub(crate) fn retirement_receiver() -> crossbeam_channel::Receiver<Retirement> {
    retirement_channel().1.clone()
}

fn retirement_wake_channel() -> &'static (
    crossbeam_channel::Sender<()>,
    crossbeam_channel::Receiver<()>,
) {
    static CHANNEL: OnceLock<(crossbeam_channel::Sender<()>, crossbeam_channel::Receiver<()>)> =
        OnceLock::new();
    CHANNEL.get_or_init(|| crossbeam_channel::bounded(1))
}

pub(crate) fn retirement_wake_receiver() -> crossbeam_channel::Receiver<()> {
    retirement_wake_channel().1.clone()
}

pub(crate) fn wake_retirements() {
    // A wake is only a nudge to re-read quit admission; coalescing is safe.
    let _ = retirement_wake_channel().0.try_send(());
}

fn filetime(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

#[derive(PartialEq, Eq)]
struct FocusView {
    desktop: Option<Vec<u8>>,
    focused: usize,
    monitors: Vec<(isize, String, usize, u64)>,
}

struct Navigation {
    generation: u64,
    last_change: u64,
    previous: Option<FocusView>,
}

pub(super) fn observe_wm(wm: &WindowManager) -> u64 {
    let mut nav = NAVIGATION.lock();
    let view = FocusView {
        desktop: wm.virtual_desktop_id.clone(),
        focused: wm.focused_monitor_idx(),
        monitors: wm
            .monitors()
            .iter()
            .map(|m| {
                (
                    m.id,
                    m.device_id.clone(),
                    m.focused_workspace_idx(),
                    m.focused_workspace()
                        .and_then(|w| w.launch_identity.get())
                        .map_or(0, std::num::NonZeroU64::get),
                )
            })
            .collect(),
    };
    // A first sample is a baseline, not navigation after the user's click.
    if nav
        .previous
        .as_ref()
        .is_some_and(|previous| *previous != view)
    {
        nav.generation += 1;
        nav.last_change = unsafe { GetTickCount64() };
    }
    nav.previous = Some(view);
    nav.generation
}

pub(crate) fn navigation_changed() {
    let mut nav = NAVIGATION.lock();
    nav.generation += 1;
    nav.last_change = unsafe { GetTickCount64() };
    // Sample the next live view without timing this already-recorded transition twice.
    nav.previous = None;
}

fn on_associated_desktop(wm: &WindowManager) -> bool {
    crate::current_virtual_desktop() == wm.virtual_desktop_id
}

fn native_device(id: isize) -> Option<String> {
    let info = crate::windows_api::WindowsApi::monitor_info_w(HMONITOR(id as _)).ok()?;
    let mut path = None;
    // The pinned display crate uses this strict API before its general lenient display fallback.
    // Do not use the fallback (or invoke WMI serial lookups under the WM lock).
    for i in 0..64 {
        let mut device = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if !unsafe {
            EnumDisplayDevicesW(
                PCWSTR(info.szDevice.as_ptr()),
                i,
                &mut device,
                EDD_GET_DEVICE_INTERFACE_NAME,
            )
        }
        .as_bool()
        {
            return path;
        }
        if (device.StateFlags & DISPLAY_DEVICE_ACTIVE) == DISPLAY_DEVICE_ACTIVE {
            let end = device.DeviceID.iter().position(|&unit| unit == 0)?;
            if path.is_some() || end == 0 {
                return None;
            }
            path = Some(String::from_utf16(&device.DeviceID[..end]).ok()?);
        }
    }
    None
}

fn monitor_index(wm: &WindowManager, id: isize, device: &str) -> Option<usize> {
    if !native_device(id)?.eq_ignore_ascii_case(device) {
        return None;
    }
    // Compare the cached WM monitor to the same interface path, not only its reusable handle.
    let (_, id_and_class) = device.split_once('#')?;
    let (wm_id, _) = id_and_class.rsplit_once('#')?;
    let wm_id = wm_id.replace('#', "-");
    let mut matches = wm
        .monitors()
        .iter()
        .enumerate()
        .filter(|(_, m)| m.id == id && m.device_id.eq_ignore_ascii_case(&wm_id));
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

fn location(monitor: &Monitor, index: usize) -> Option<Location> {
    let workspace = monitor
        .workspaces()
        .get(index)?
        .launch_identity
        .get()?
        .get();
    Some(Location {
        monitor: monitor.id,
        workspace,
    })
}

fn index_of(monitor: &Monitor, wanted: Location) -> Option<usize> {
    if monitor.id != wanted.monitor {
        return None;
    }
    let mut indices = monitor.workspaces().iter().enumerate().filter(|(_, ws)| {
        ws.launch_identity
            .get()
            .is_some_and(|id| id.get() == wanted.workspace)
    });
    let (index, _) = indices.next()?;
    indices.next().is_none().then_some(index)
}

fn focused(wm: &WindowManager) -> Option<Location> {
    let monitor = wm.focused_monitor()?;
    location(monitor, monitor.focused_workspace_idx())
}

fn reply(pipe: HANDLE, text: &str) -> bool {
    write_all(pipe, text.as_bytes())
}
fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

fn paired_shell(peer: &OwnedHandle) -> Option<()> {
    // Match the installed console and GUI Quickshell images beside this WM's package.
    // No caller, PATH, or environment override may confer authority to release a thread.
    let wm = std::env::current_exe().ok()?;
    let shell = wm.parent()?.parent()?.parent()?.join("qs");
    let mut actual = vec![0u16; 32768];
    let mut length = actual.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            raw(peer),
            PROCESS_NAME_WIN32,
            PWSTR(actual.as_mut_ptr()),
            &mut length,
        )
        .ok()?;
    }
    let actual = actual.get(..length as usize)?;
    ["qs.exe", "qsw.exe"]
        .iter()
        .any(|name| {
            let expected: Vec<u16> = shell.join(name).as_os_str().encode_wide().collect();
            unsafe { CompareStringOrdinal(actual, &expected, true) == CSTR_EQUAL }
        })
        .then_some(())
}

fn same_local_user(peer: &OwnedHandle) -> Option<()> {
    #[repr(C)]
    struct TokenUserBuffer {
        user: TOKEN_USER,
        sid: [u8; SECURITY_MAX_SID_SIZE as usize],
    }

    fn read_user(process: HANDLE, buffer: &mut TokenUserBuffer) -> Option<()> {
        let mut token = HANDLE::default();
        let mut written = 0;
        unsafe {
            OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
            let token = OwnedHandle::from_raw_handle(token.0);
            GetTokenInformation(
                raw(&token),
                TokenUser,
                Some(std::ptr::from_mut(buffer).cast()),
                std::mem::size_of::<TokenUserBuffer>() as u32,
                &mut written,
            )
            .ok()?;
        }
        (written as usize >= std::mem::size_of::<TOKEN_USER>()).then_some(())
    }

    // The returned SID points into the buffer; keep both buffers in place until comparison.
    let mut own = TokenUserBuffer {
        user: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    };
    let mut client = TokenUserBuffer {
        user: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    };
    read_user(unsafe { GetCurrentProcess() }, &mut own)?;
    read_user(raw(peer), &mut client)?;
    unsafe { EqualSid(own.user.User.Sid, client.user.User.Sid).ok() }
}

fn peer(pipe: HANDLE) -> Option<(u32, OwnedHandle)> {
    let (mut pid, mut pipe_session, mut peer_session, mut own_session) = (0, 0, 0, 0);
    unsafe {
        GetNamedPipeClientProcessId(pipe, &mut pid).ok()?;
        GetNamedPipeClientSessionId(pipe, &mut pipe_session).ok()?;
        ProcessIdToSessionId(pid, &mut peer_session).ok()?;
        ProcessIdToSessionId(std::process::id(), &mut own_session).ok()?;
    }
    if pid == 0 || peer_session != pipe_session || peer_session != own_session {
        return None;
    }
    let handle = unsafe {
        OpenProcess(
            PROCESS_DUP_HANDLE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )
        .ok()?
    };
    let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
    same_local_user(&handle)?;
    paired_shell(&handle)?;
    (unsafe { WaitForSingleObject(raw(&handle), 0) } == WAIT_TIMEOUT).then_some((pid, handle))
}

fn receive_line(pipe: HANDLE, deadline: Instant) -> Option<String> {
    let mut line = HandoffLine::default();
    while Instant::now() < deadline {
        let mut available = 0;
        unsafe {
            PeekNamedPipe(pipe, None, 0, None, Some(&mut available), None).ok()?;
        }
        if available > 0 {
            let mut buffer = [0u8; HandoffLine::LIMIT];
            let mut read = 0;
            if available as usize > buffer.len() {
                return None;
            }
            unsafe {
                ReadFile(
                    pipe,
                    Some(&mut buffer[..available as usize]),
                    Some(&mut read),
                    None,
                )
                .ok()?;
            }
            if let Some(complete) = line.append(&buffer[..read as usize]).ok()? {
                return Some(complete.to_owned());
            }
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    None
}

fn child_of(pid: u32, parent: u32) -> bool {
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut next = unsafe { Process32FirstW(raw(&snapshot), &mut entry) };
    while next.is_ok() {
        if entry.th32ProcessID == pid {
            return entry.th32ParentProcessID == parent && entry.cntThreads == 1;
        }
        next = unsafe { Process32NextW(raw(&snapshot), &mut entry) };
    }
    false
}

fn duplicate(
    owner: HANDLE,
    handle: HANDLE,
    access: u32,
    options: DUPLICATE_HANDLE_OPTIONS,
) -> Option<OwnedHandle> {
    let mut owned = HANDLE::default();
    unsafe {
        DuplicateHandle(
            owner,
            handle,
            GetCurrentProcess(),
            &mut owned,
            access,
            false,
            options,
        )
        .ok()?;
    }
    Some(unsafe { OwnedHandle::from_raw_handle(owned.0) })
}

fn from_peer(peer: &OwnedHandle, handle: isize) -> Option<OwnedHandle> {
    // Never acquire an operation the peer's own handle could not perform.
    duplicate(raw(peer), HANDLE(handle as _), 0, DUPLICATE_SAME_ACCESS)
}

fn query_job<T: Default>(job: &OwnedHandle, class: JOBOBJECTINFOCLASS) -> Option<T> {
    let mut value = T::default();
    unsafe {
        QueryInformationJobObject(
            Some(raw(job)),
            class,
            (&mut value as *mut T).cast(),
            std::mem::size_of::<T>() as u32,
            None,
        )
        .ok()?;
    }
    Some(value)
}

fn is_armed_job(job: &OwnedHandle, count: u32) -> bool {
    let limits =
        query_job::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(job, JobObjectExtendedLimitInformation);
    let accounting = query_job::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>(
        job,
        JobObjectBasicAccountingInformation,
    );
    limits.is_some_and(|info| {
        info.BasicLimitInformation.LimitFlags == JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    }) && accounting
        .is_some_and(|info| info.ActiveProcesses == count && info.TotalProcesses == count)
}

fn set_job_kill(job: &OwnedHandle, armed: bool) -> bool {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    if armed {
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    }
    unsafe {
        SetInformationJobObject(
            raw(job),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
        .is_ok()
    }
}

struct CreationCustody {
    job: OwnedHandle,
    done: OwnedHandle,
    peer: OwnedHandle,
    observed: bool,
    // Drop after the kernel handles: this guard is the orderly quit settlement receipt.
    _admission: policy::CreationAdmission<'static>,
}

impl CreationCustody {
    fn adopt(peer: OwnedHandle, job: isize, done: isize) -> Option<Self> {
        let _admission = CREATION.enter(crate::quit::requested)?;
        let job = from_peer(&peer, job)?;
        let done = from_peer(&peer, done)?;
        if !is_armed_job(&job, 0) || unsafe { WaitForSingleObject(raw(&done), 0) } != WAIT_TIMEOUT {
            return None;
        }
        // Reject wrong object types before publishing the authorization to create.
        unsafe { ResetEvent(raw(&done)).ok()? };
        Some(Self {
            job,
            done,
            peer,
            observed: false,
            _admission,
        })
    }
}

impl Drop for CreationCustody {
    fn drop(&mut self) {
        if !self.observed {
            return; // no create permission was published
        }
        // Disconnect/expiry alone does not settle an in-flight CreateProcessW. Before closing the
        // job, observe the creation fence or the actual kernel exit of the exact shell process.
        // This runs only on this request's worker, never under the WM lock.
        if unsafe { WaitForMultipleObjects(&[raw(&self.done), raw(&self.peer)], false, NEVER) }
            == WAIT_FAILED
        {
            tracing::warn!(
                "temporary app workspace: creation fence wait failed; waiting for shell exit"
            );
            let _ = unsafe { WaitForSingleObject(raw(&self.peer), NEVER) };
        }
    }
}

struct PreparedChild {
    process: OwnedHandle,
    thread: OwnedHandle,
}

impl PreparedChild {
    fn release(self, job: &OwnedHandle) -> bool {
        // The live WM is the only owner allowed to cross this boundary. Shell death before or
        // after the next call cannot interrupt our release/cancellation continuation.
        if !set_job_kill(job, false) {
            return false; // job remains armed; dropping it cancels the child
        }
        match unsafe { ResumeThread(raw(&self.thread)) } {
            0 | 1 => true, // a running thread is never a termination target
            _ => {
                // This exact child never ran: no release, or a positive suspend count remains.
                if unsafe { TerminateProcess(raw(&self.process), ERROR_CANCELLED.0) }.is_err()
                    && unsafe { WaitForSingleObject(raw(&self.process), 0) } != WAIT_OBJECT_0
                    && !set_job_kill(job, true)
                {
                    tracing::error!(
                        "temporary app workspace: both exact suspended cancellation paths failed"
                    );
                }
                false
            }
        }
    }
}

fn duplicate_child(
    custody: &CreationCustody,
    parent: u32,
    (process, thread): (isize, isize),
    earliest: u64,
) -> Option<(u32, OwnedHandle, PreparedChild)> {
    if unsafe { WaitForSingleObject(raw(&custody.done), 0) } != WAIT_OBJECT_0 {
        return None;
    }
    let process = from_peer(&custody.peer, process)?;
    let thread = from_peer(&custody.peer, thread)?;
    let pid = unsafe { GetProcessId(raw(&process)) };
    let mut member = BOOL::default();
    unsafe { IsProcessInJob(raw(&process), Some(raw(&custody.job)), &mut member).ok()? };
    if pid == 0
        || !member.as_bool()
        || !is_armed_job(&custody.job, 1)
        || unsafe { GetProcessIdOfThread(raw(&thread)) } != pid
    {
        return None;
    }
    let (mut creation, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe {
        GetProcessTimes(
            raw(&process),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .ok()?;
    }
    let created = filetime(creation);
    if created < earliest || !child_of(pid, parent) {
        return None;
    }
    let observer = duplicate(
        unsafe { GetCurrentProcess() },
        raw(&process),
        (PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION).0,
        DUPLICATE_HANDLE_OPTIONS(0),
    )?;
    Some((pid, observer, PreparedChild { process, thread }))
}

struct Running {
    lease: Lease,
    device: Arc<str>,
    pid: u32,
    process: Arc<OwnedHandle>,
    awaiting_window: bool,
}

pub(crate) fn reserves_for_launcher(workspace: &Workspace) -> bool {
    workspace.launch_identity.get().is_some_and(|id| {
        ACTIVE
            .lock()
            .iter()
            .any(|s| s.lease.temporary.workspace == id.get())
    })
}

/// Unlike drop admission, reclaiming session state must also leave the live
/// launcher return route intact until its owner has settled.
pub(crate) fn owns_numbered_workspace(workspace: &Workspace) -> bool {
    workspace.launch_identity.get().is_some_and(|id| {
        ACTIVE.lock().iter().any(|session| {
            session.lease.temporary.workspace == id.get() || session.lease.origin.workspace == id.get()
        })
    })
}

fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

pub(crate) type ExistingWorkspacePlacement = ((usize, usize), (u32, u32));

pub(crate) fn existing_workspace_placement(
    wm: &WindowManager,
    hwnd: isize,
) -> Option<ExistingWorkspacePlacement> {
    launcher_open::initial_placement(wm, hwnd)
}

pub(crate) fn existing_workspace_placement_failed(hwnd: isize, owner: (u32, u32)) {
    launcher_open::placement_failed(hwnd, owner);
}

/// Only the initializing temporary app can bypass a geometry-derived monitor guess. Its first
/// managed HWND can issue FocusChange while its selected-monitor placement is still queued.
/// Never override a known HWND assigned elsewhere or an ordinary move/resize event.
pub(crate) fn owns_initial_placement(wm: &WindowManager, hwnd: isize) -> bool {
    let pending = {
        let sessions = ACTIVE.lock();
        if !sessions.iter().any(|s| s.awaiting_window) {
            return false;
        }
        let pid = pid_of(HWND(hwnd as _));
        sessions
            .iter()
            .find(|s| s.awaiting_window && s.pid == pid)
            .map(|s| (s.lease, s.device.clone(), s.process.clone()))
    };
    let Some((lease, device, process)) = pending else {
        return false;
    };
    let Some(index) = monitor_index(wm, lease.temporary.monitor, &device) else {
        return false;
    };
    let Some(slot) = index_of(&wm.monitors()[index], lease.temporary) else {
        return false;
    };
    lease.still_current(focused(wm), observe_wm(wm))
        && policy::initial_placement_may_route(wm.known_hwnds.get(&hwnd).copied(), (index, slot))
        && unsafe { WaitForSingleObject(raw(&process), 0) } == WAIT_TIMEOUT
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ForegroundWitness {
    hwnd: HWND,
    owner: (u32, u32),
    monitor: isize,
}

fn foreground_witness() -> Option<ForegroundWitness> {
    let hwnd = unsafe { GetForegroundWindow() };
    let (owner, monitor) = if hwnd.0.is_null() {
        ((0, 0), 0)
    } else {
        let owner = WindowsApi::window_thread_process_id(hwnd.0 as isize);
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) }.0 as isize;
        if owner.0 == 0 || owner.1 == 0 || monitor == 0 {
            return None;
        }
        (owner, monitor)
    };
    (unsafe { GetForegroundWindow() } == hwnd).then_some(ForegroundWitness {
        hwnd,
        owner,
        monitor,
    })
}

struct ReservationOrigin {
    previous: Location,
    previous_device: String,
    last_selected: Option<usize>,
    foreground: Option<ForegroundWitness>,
    windows: Vec<(isize, (u32, u32))>,
}

fn visible_window_owners(workspace: &Workspace) -> Vec<(isize, (u32, u32))> {
    workspace
        .member_windows()
        .filter_map(|window| {
            window
                .visible_workspace_owner()
                .map(|owner| (window.hwnd, owner))
        })
        .collect()
}

fn reserve(wm: &mut WindowManager, index: usize, id: isize, device: &str) -> Option<Lease> {
    let monitor = wm.monitors().get(index)?;
    let origin = location(monitor, monitor.focused_workspace_idx())?;
    if ACTIVE
        .lock()
        .iter()
        .any(|s| s.lease.temporary.monitor == id)
    {
        return None;
    }
    let append = monitor.new_workspace_idx();
    let numbered = super::numbered_workspaces();
    let temp_index = if numbered {
        // Keep ordinary append priority, but dense keyboard allocation can
        // fill the vector without occupying every numbered route.
        std::iter::once(append).chain(0..append.min(IDS_PER_MONITOR))
            .find(|&slot| monitor.numbered_temporary_workspace_available(index, slot))?
    } else {
        if append >= IDS_PER_MONITOR
            || monitor.workspace_names.contains_key(&append)
            || super::rules::has_workspace_rule(workspace_id(index, append))
        {
            return None;
        }
        append
    };

    let last_selected = monitor.last_focused_workspace;
    let windows = visible_window_owners(monitor.focused_workspace()?);
    let previous_index = wm.focused_monitor_idx();
    let previous_monitor = wm.focused_monitor()?.id;
    let previous_device = if previous_monitor == id {
        device.to_owned()
    } else {
        native_device(previous_monitor)?
    };
    if monitor_index(wm, previous_monitor, &previous_device) != Some(previous_index) {
        return None;
    }
    let previous_workspace = wm
        .focused_monitor_mut()?
        .focused_workspace_mut()?
        .launch_identity
        .capture()?;
    let prior = ReservationOrigin {
        previous: Location {
            monitor: previous_monitor,
            workspace: previous_workspace.get(),
        },
        previous_device,
        last_selected,
        foreground: foreground_witness(),
        windows,
    };

    // Stamp a new lease identity, even when borrowing a reusable dense slot.
    let mut workspace = wm.monitors()[index].fresh_workspace();
    let identity = workspace.launch_identity.capture()?;
    if previous_index == index {
        // A same-monitor launcher switch must invalidate older queued reveal presses
        // just like ordinary workspace input. The raw selector is also used by reveal.
        crate::desktop_reveal::note_app_input();
        crate::desktop_reveal::route_changed();
    }
    wm.focus_existing_monitor(index);
    let monitor = &mut wm.monitors_mut()[index];
    if temp_index == append {
        monitor.append_dynamic_workspace(workspace);
    } else {
        monitor.workspaces_mut()[temp_index].launch_identity = workspace.launch_identity;
    }
    monitor.focus_existing_workspace(temp_index);
    let temporary = Location {
        monitor: id,
        workspace: identity.get(),
    };
    // Capture our own selection and epoch before any fallible load or external callback.
    let lease = Lease {
        origin,
        temporary,
        navigation: observe_wm(wm),
    };
    if let Err(error) = wm.load_selected_workspace() {
        tracing::warn!(%error, "temporary app workspace: reservation load failed");
        let reverted = rollback_reservation(wm, lease, device, prior);
        cleanup(wm, lease, device);
        if reverted {
            wm.publish_selected_workspace();
        }
        return None;
    }
    if !lease.still_current(focused(wm), observe_wm(wm)) {
        cleanup(wm, lease, device);
        return None;
    }
    Some(lease)
}

fn rollback_reservation(
    wm: &mut WindowManager,
    lease: Lease,
    device: &str,
    prior: ReservationOrigin,
) -> bool {
    let Some((index, slot, origin)) = current_route(wm, lease, device) else {
        return false;
    };
    let Some(previous) = monitor_index(wm, prior.previous.monitor, &prior.previous_device) else {
        return false;
    };
    let previous_monitor = &wm.monitors()[previous];
    let previous_slot = if previous == index {
        origin
    } else {
        previous_monitor.focused_workspace_idx()
    };
    if location(previous_monitor, previous_slot) != Some(prior.previous) {
        return false;
    }

    let restored = super::special::with_canvas_selection(|canvas| {
        // Read actual native focus last. Allow an unchanged exact foreground (including on
        // the other display), or a same-display shell desktop created by the failed switch.
        if workspace_has_foreign_contents(wm, index, slot, None, canvas)
            || !wm.monitors()[index].workspaces()[slot].is_empty()
            || !foreground_witness().is_some_and(|now| {
                (Some(now) == prior.foreground
                    || (now.monitor == lease.temporary.monitor
                        && now.hwnd == unsafe { GetShellWindow() }))
                    && now.hwnd == unsafe { GetForegroundWindow() }
            })
            || crate::quit::requested()
        {
            return false;
        }
        // These existing identities are verified under this same WM lock. Invert only the
        // model selection here: no allocation, palette, native focus, or new switch animation.
        if previous == index {
            crate::desktop_reveal::route_changed();
        }
        wm.focus_existing_monitor(previous);
        let monitor = &mut wm.monitors_mut()[index];
        monitor.focus_existing_workspace(origin);
        monitor.last_focused_workspace = prior.last_selected;
        true
    });
    if !restored {
        return false;
    }
    crate::animation::workspace::workspace_shown_immediately(lease.temporary.monitor, origin);
    // One stale/destroyed member cannot veto other visible members' inverses.
    // Keep the original owner through admission and the eventual native write.
    let workspace = &mut wm.monitors_mut()[index].workspaces_mut()[origin];
    let _ = workspace.restore_visibility_with(|window| {
        if let Some(&(_, owner)) = prior.windows.iter().find(|(hwnd, _)| *hwnd == window.hwnd) {
            window.restore_for_workspace_owner(owner);
        }
    });
    true
}

fn workspace_has_foreign_contents(
    wm: &WindowManager,
    index: usize,
    slot: usize,
    owned_pid: Option<u32>,
    canvas: Option<(usize, usize)>,
) -> bool {
    let workspace = &wm.monitors()[index].workspaces()[slot];
    canvas == Some((index, slot))
        || workspace
            .containers()
            .iter()
            .chain(workspace.monocle_container.iter())
            .flat_map(|container| container.windows().iter())
            .chain(workspace.floating_windows())
            .chain(workspace.maximized_window.iter())
            .any(|window| {
                let hwnd = HWND(window.hwnd as _);
                let live = unsafe { IsWindow(Some(hwnd)).as_bool() };
                live && owned_pid.is_none_or(|pid| pid_of(hwnd) != pid)
            })
}

fn current_route(wm: &WindowManager, lease: Lease, device: &str) -> Option<(usize, usize, usize)> {
    if wm.is_paused
        || !on_associated_desktop(wm)
        || !lease.still_current(focused(wm), observe_wm(wm))
    {
        return None;
    }
    let index = monitor_index(wm, lease.temporary.monitor, device)?;
    let monitor = &wm.monitors()[index];
    Some((
        index,
        index_of(monitor, lease.temporary)?,
        index_of(monitor, lease.origin)?,
    ))
}

fn native_focus(
    wm: &WindowManager,
    lease: Lease,
    index: usize,
    slot: usize,
    owned_pid: Option<u32>,
) -> (isize, NativeForeground) {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() && owned_pid.is_some() {
        // A real accepted app just exited and USER may still be between foreground windows.
        // With no HWND to displace, only an unambiguous live cursor monitor can admit a restore.
        let mut cursor = POINT::default();
        if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
            let actual = unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONULL) }.0 as isize;
            if unsafe { GetForegroundWindow() } == hwnd {
                return (actual, NativeForeground::NoForegroundAfterExit);
            }
        }
    }
    if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
        return (0, NativeForeground::Unrelated);
    }
    let actual = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) }.0 as isize;
    let owner = if unsafe { GetShellWindow() } == hwnd {
        NativeForeground::ShellDesktop
    } else if owned_pid.is_some_and(|pid| pid_of(hwnd) == pid)
        && wm.known_hwnds.get(&(hwnd.0 as isize)) == Some(&(index, slot))
        && actual == lease.temporary.monitor
    {
        NativeForeground::OwnedWorkspace
    } else {
        NativeForeground::Unrelated
    };
    // If USER changed foreground while looking at its owner and monitor, refuse rather than mix samples.
    if unsafe { GetForegroundWindow() } != hwnd {
        return (0, NativeForeground::Unrelated);
    }
    (actual, owner)
}

pub(crate) fn apply_retirement(wm: &mut WindowManager, message: Retirement) -> Option<Retirement> {
    if crate::quit::requested() {
        return Some(message);
    }
    let origin = retirement_destination(wm, &message);
    if crate::quit::requested() {
        // Quit can be requested while sampling the route or native foreground.
        // Do not release ACTIVE or consume the one-shot decision yet.
        return Some(message);
    }
    if let Some(origin) = origin
        && let Err(error) = wm.focus_workspace(origin)
    {
        tracing::warn!(%error, "temporary app workspace: prior focus failed");
    }
    let Retirement { lease, device, .. } = &message;
    ACTIVE.lock().retain(|s| s.lease.temporary != lease.temporary);
    cleanup(wm, *lease, device);
    None
}

fn retirement_destination(wm: &WindowManager, message: &Retirement) -> Option<usize> {
    let lease = message.lease;
    let index = monitor_index(wm, lease.temporary.monitor, &message.device)?;
    let monitor = &wm.monitors()[index];
    let slot = index_of(monitor, lease.temporary)?;
    let origin = index_of(monitor, lease.origin)?;
    let owned_pid = message.owned.as_ref().map(|(pid, _process)| *pid);
    let foreign = super::special::with_canvas_selection(|canvas| {
        workspace_has_foreign_contents(wm, index, slot, owned_pid, canvas)
    });
    if wm.is_paused
        || !on_associated_desktop(wm)
        || !lease.may_restore(focused(wm), observe_wm(wm), location(monitor, origin), foreign)
    {
        return None;
    }
    // Sample the actual foreground last, under the same WM lock used by focus events.
    let (actual, owner) = native_focus(wm, lease, index, slot, owned_pid);
    policy::native_restore_allowed(lease.temporary.monitor, actual, owner).then_some(origin)
}

fn cleanup(wm: &mut WindowManager, lease: Lease, device: &str) {
    if crate::quit::requested() {
        return;
    }
    // Numbered admission reuses holes under the WM lock. Leave the storage,
    // previous route and any per-slot configuration in place.
    if super::numbered_workspaces() {
        return;
    }
    let Some(index) = monitor_index(wm, lease.temporary.monitor, device) else {
        return;
    };
    let Some(monitor) = wm.monitors_mut().get_mut(index) else {
        return;
    };
    let Some(slot) = index_of(monitor, lease.temporary) else {
        return;
    };
    let visible = monitor.focused_workspace_idx() == slot;
    super::special::with_canvas_selection(|canvas| {
        let workspace = &monitor.workspaces()[slot];
        if lease.may_remove(
            location(monitor, slot),
            visible,
            workspace.is_empty() && canvas != Some((index, slot)),
            slot + 1 == monitor.workspaces().len(),
        ) && workspace.name.is_none()
            && workspace.workspace_config.is_none()
            && !monitor.workspace_names.contains_key(&slot)
            && !super::rules::has_workspace_rule(workspace_id(index, slot))
        {
            monitor.workspaces_mut().pop_back();
            if monitor.last_focused_workspace == Some(slot) {
                monitor.last_focused_workspace = None;
            }
        }
    });
}

pub(crate) fn exact_window_monitor(hwnd: isize) -> isize {
    unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONULL) }.0 as isize
}

fn publish_launcher_membership(wm: &WindowManager) {
    super::ipc::on_state(&crate::state::State::from(wm));
}

fn placed_window(wm: &WindowManager, target: Location, device: &str, pid: u32) -> Option<isize> {
    let index = monitor_index(wm, target.monitor, device)?;
    let slot = index_of(&wm.monitors()[index], target)?;
    wm.known_hwnds
        .keys()
        .copied()
        .find(|&hwnd| window_matches_slot(wm, (index, slot), target.monitor, pid, hwnd))
}

fn window_matches_slot(
    wm: &WindowManager,
    pair: (usize, usize),
    monitor: isize,
    pid: u32,
    hwnd: isize,
) -> bool {
    if wm.known_hwnds.get(&hwnd) != Some(&pair) {
        return false;
    }
    let native = HWND(hwnd as _);
    unsafe {
        pid_of(native) == pid
            && IsWindowVisible(native).as_bool()
            && GetAncestor(native, GA_ROOT) == native
            && GetWindow(native, GW_OWNER).is_err()
            && MonitorFromWindow(native, MONITOR_DEFAULTTONULL).0 as isize == monitor
    }
}

fn finish(
    wm: &Arc<Mutex<WindowManager>>,
    lease: Lease,
    device: Arc<str>,
    owned: Option<(u32, Arc<OwnedHandle>)>,
) {
    let retry_cleanup = owned.is_some() && !super::numbered_workspaces();
    let _ = retirement_sender().send(Retirement {
        lease,
        device: device.clone(),
        owned,
    });
    // The HWND is already destroyed on process exit; queued WM bookkeeping may still own a tile.
    // Never retry restoration: this delayed pass can only remove the exact inactive empty tail.
    if retry_cleanup {
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(80));
            if crate::quit::requested() {
                break;
            }
            cleanup(&mut wm.lock(), lease, &device);
        }
    }
}

fn watch_exit(
    shared: &Arc<Mutex<WindowManager>>,
    lease: Lease,
    device: Arc<str>,
    pid: u32,
    process: Arc<OwnedHandle>,
) {
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        if unsafe { WaitForSingleObject(raw(&process), NEVER) } == WAIT_OBJECT_0 {
            tracing::info!(pid, "temporary app workspace: owned process exited");
            finish(&shared, lease, device, Some((pid, process)));
        } else {
            // Wait failure is not exit. Release bookkeeping but do not navigate.
            ACTIVE
                .lock()
                .retain(|s| s.lease.temporary != lease.temporary);
        }
    });
}

pub(super) fn serve(pipe: HANDLE, shared: &Arc<Mutex<WindowManager>>, line: &str) {
    // Protocol replies are bounded as well as reads, including the small commit write under
    // the WM lock. Do not change the transport of other requests/subscriptions.
    if unsafe { SetNamedPipeHandleState(pipe, Some(&PIPE_NOWAIT), None, None) }.is_err() {
        return;
    }
    if crate::quit::requested() {
        reply(pipe, "unavailable\n");
        return;
    }
    let (foreground, request) = match policy::open_request(line) {
        Some((hwnd, request)) => (Some(hwnd), Some(request)),
        None => (None, policy::request(line)),
    };
    let Some(req) = request else {
        reply(pipe, "invalid\n");
        return;
    };
    let Some((parent, peer)) = peer(pipe) else {
        reply(pipe, "unavailable\n");
        return;
    };
    let device: Arc<str> = req.device.into();
    let (navigation, origin) = {
        let Some(mut wm) = shared.try_lock_for(Duration::from_millis(450)) else {
            reply(pipe, "unavailable\n");
            return;
        };
        let Some(index) = monitor_index(&wm, req.monitor, &device)
            .filter(|_| !crate::quit::requested() && !wm.is_paused && on_associated_desktop(&wm))
        else {
            reply(pipe, "unavailable\n");
            return;
        };
        observe_wm(&wm);
        if !policy::fresh_click(
            req.click_tick,
            unsafe { GetTickCount64() },
            NAVIGATION.lock().last_change,
        ) {
            reply(pipe, "changed\n");
            return;
        }
        let Some(workspace) = wm
            .monitors_mut()
            .get_mut(index)
            .and_then(Monitor::focused_workspace_mut)
        else {
            reply(pipe, "unavailable\n");
            return;
        };
        let Some(identity) = workspace.launch_identity.capture() else {
            reply(pipe, "unavailable\n");
            return;
        };
        (
            observe_wm(&wm),
            Location {
                monitor: req.monitor,
                workspace: identity.get(),
            },
        )
    };
    let Some(mut custody) = CreationCustody::adopt(peer, req.job, req.done) else {
        reply(pipe, "unavailable\n");
        return;
    };
    // Preflight and preparation run outside the WM lock. A slow CreateProcess cannot
    // reserve anything and cannot execute even if it returns after this deadline.
    let earliest = filetime(unsafe { GetSystemTimeAsFileTime() });
    let deadline = Instant::now() + PREPARE;
    if crate::quit::requested() || !reply(pipe, "observed\n") {
        return;
    }
    custody.observed = true;
    if let Some(hwnd) = foreground {
        let target = launcher_open::Target { origin, navigation, device, launcher: hwnd, parent };
        launcher_open::serve(pipe, shared, target, custody, earliest, deadline);
        return;
    }
    let prepared = receive_line(pipe, deadline)
        .as_deref()
        .and_then(policy::prepared_handles)
        .and_then(|handles| duplicate_child(&custody, parent, handles, earliest));
    let Some((pid, process, child)) = prepared else {
        reply(pipe, "unavailable\n");
        return;
    };
    let process = Arc::new(process);

    let lease = {
        let Some(mut wm) = shared.try_lock_until(deadline) else {
            reply(pipe, "unavailable\n");
            return;
        };
        let Some(index) = monitor_index(&wm, req.monitor, &device)
            .filter(|_| !crate::quit::requested() && !wm.is_paused && on_associated_desktop(&wm))
        else {
            reply(pipe, "unavailable\n");
            return;
        };
        let monitor = &wm.monitors()[index];
        if navigation != observe_wm(&wm)
            || location(monitor, monitor.focused_workspace_idx()) != Some(origin)
        {
            reply(pipe, "changed\n");
            return;
        }
        if Instant::now() >= deadline
            || unsafe { WaitForSingleObject(raw(&process), 0) } != WAIT_TIMEOUT
        {
            reply(pipe, "unavailable\n");
            return;
        }
        let Some(lease) = reserve(&mut wm, index, req.monitor, &device) else {
            reply(pipe, "unavailable\n");
            return;
        };
        if monitor_index(&wm, req.monitor, &device) != Some(index)
            || !on_associated_desktop(&wm)
            || Instant::now() >= deadline
            || crate::quit::requested()
        {
            let _ = retirement_sender().send(Retirement {
                lease,
                device,
                owned: None,
            });
            reply(pipe, "changed\n");
            return;
        }
        ACTIVE.lock().push(Running {
            lease,
            device: device.clone(),
            pid,
            process: process.clone(),
            awaiting_window: true,
        });
        // Placement is installed before the shell can consent to final release. The armed job
        // and both exact child handles already belong to the WM, which alone can resume.
        if !reply(pipe, "commit\n") {
            let _ = retirement_sender().send(Retirement {
                lease,
                device,
                owned: None,
            });
            return;
        }
        lease
    };

    let released = receive_line(pipe, deadline).as_deref() == Some("release\n")
        && shared.try_lock_until(deadline).is_some_and(|wm| {
            let Some((index, slot, _)) = current_route(&wm, lease, &device) else {
                return false;
            };
            super::special::with_canvas_selection(|canvas| {
                // The child has not run: every live member is foreign, even if navigation
                // never moved. Pin the canvas alongside the WM model until final emission.
                !workspace_has_foreign_contents(&wm, index, slot, None, canvas)
                    && unsafe { WaitForSingleObject(raw(&custody.peer), 0) } == WAIT_TIMEOUT
                    && Instant::now() < deadline
                    && !crate::quit::requested()
                    && child.release(&custody.job)
            })
        });
    drop(custody); // armed on refusal, disarmed before any successful resume
    if !released {
        finish(shared, lease, device, None);
        reply(pipe, "changed\n");
        return;
    }
    // From here pipe/shell lifetime is irrelevant. Observe the app without kill authority.
    let deadline = Instant::now() + SHOW_DEADLINE;
    let mut witness = StartupWitness::default();
    while Instant::now() < deadline {
        let process_still_alive = unsafe { WaitForSingleObject(raw(&process), 40) } == WAIT_TIMEOUT;
        if !process_still_alive {
            // A transient root's signal cannot establish application closure. Leave the bounded
            // association window open for a delegated window and only recover on startup failure.
            std::thread::sleep(Duration::from_millis(40));
        }
        let wm = shared.lock();
        if crate::quit::requested()
            || !on_associated_desktop(&wm)
            || !lease.still_current(focused(&wm), observe_wm(&wm))
        {
            break;
        }
        let window = process_still_alive
            .then(|| placed_window(&wm, lease.temporary, &device, pid))
            .flatten();
        if witness.sample(window, Instant::now()) {
            if let Some(running) = ACTIVE
                .lock()
                .iter_mut()
                .find(|s| s.lease.temporary == lease.temporary)
            {
                running.awaiting_window = false;
            }
            drop(wm);
            tracing::info!(pid, hwnd = ?window, monitor = lease.temporary.monitor, "temporary app workspace: associated window");
            watch_exit(shared, lease, device, pid, process);
            reply(pipe, "launched\n");
            return;
        }
    }
    // A root that never owns a visible managed window is not an accepted app (broker, updater,
    // single-instance handoff, rule-excluded window, or slow startup). Never retry/kill it.
    tracing::info!(pid, "temporary app workspace: no verified app association");
    finish(shared, lease, device, None);
    reply(pipe, "unconfirmed\n");
}
