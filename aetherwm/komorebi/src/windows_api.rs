use color_eyre::eyre;
use color_eyre::eyre::Error;
use color_eyre::eyre::OptionExt;
use color_eyre::eyre::bail;
use core::ffi::c_void;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::convert::TryFrom;
use std::mem::size_of;
use std::path::Path;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Foundation::GetLastError;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::POINT;
use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::SetLastError;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::Foundation::WPARAM;
use windows::Win32::Graphics::Dwm::DWM_CLOAKED_APP;
use windows::Win32::Graphics::Dwm::DWM_CLOAKED_INHERITED;
use windows::Win32::Graphics::Dwm::DWM_CLOAKED_SHELL;
use windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR;
use windows::Win32::Graphics::Dwm::DWMWA_CLOAKED;
use windows::Win32::Graphics::Dwm::DWMWA_COLOR_NONE;
use windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS;
use windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE;
use windows::Win32::Graphics::Dwm::DWMWCP_ROUND;
use windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE;
use windows::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::Graphics::Gdi::EnumDisplayMonitors;
use windows::Win32::Graphics::Gdi::GetMonitorInfoW;
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST;
use windows::Win32::Graphics::Gdi::MONITORENUMPROC;
use windows::Win32::Graphics::Gdi::MONITORINFOEXW;
use windows::Win32::Graphics::Gdi::MonitorFromPoint;
use windows::Win32::Graphics::Gdi::MonitorFromWindow;
use windows::Win32::Graphics::Gdi::Rectangle;
use windows::Win32::Graphics::Gdi::RoundRect;
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::HPOWERNOTIFY;
use windows::Win32::System::Power::RegisterPowerSettingNotification;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::Threading::OpenProcess;
use windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS;
use windows::Win32::System::Threading::PROCESS_NAME_WIN32;
use windows::Win32::System::Threading::PROCESS_QUERY_INFORMATION;
use windows::Win32::System::Threading::QueryFullProcessImageNameW;
use windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT;
use windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
use windows::Win32::UI::HiDpi::GetDpiForMonitor;
use windows::Win32::UI::HiDpi::GetThreadDpiAwarenessContext;
use windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI;
use windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
use windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT_MOUSE;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_LEFTDOWN;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_LEFTUP;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEINPUT;
use windows::Win32::UI::Input::KeyboardAndMouse::SendInput;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU;
use windows::Win32::UI::Shell::DWPOS_FILL;
use windows::Win32::UI::Shell::DesktopWallpaper;
use windows::Win32::UI::Shell::IDesktopWallpaper;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::Win32::UI::WindowsAndMessaging::BringWindowToTop;
use windows::Win32::UI::WindowsAndMessaging::CW_USEDEFAULT;
use windows::Win32::UI::WindowsAndMessaging::CreateWindowExW;
use windows::Win32::UI::WindowsAndMessaging::DEV_BROADCAST_DEVICEINTERFACE_W;
use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
use windows::Win32::UI::WindowsAndMessaging::GW_HWNDNEXT;
use windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE;
use windows::Win32::UI::WindowsAndMessaging::GWL_STYLE;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::Win32::UI::WindowsAndMessaging::GetLayeredWindowAttributes;
use windows::Win32::UI::WindowsAndMessaging::GetTopWindow;
use windows::Win32::UI::WindowsAndMessaging::GetWindow;
use windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
use windows::Win32::UI::WindowsAndMessaging::HDEVNOTIFY;
use windows::Win32::UI::WindowsAndMessaging::HWND_BOTTOM;
use windows::Win32::UI::WindowsAndMessaging::HWND_TOP;
use windows::Win32::UI::WindowsAndMessaging::IsIconic;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows::Win32::UI::WindowsAndMessaging::IsZoomed;
use windows::Win32::UI::WindowsAndMessaging::LWA_ALPHA;
use windows::Win32::UI::WindowsAndMessaging::MoveWindow;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::Win32::UI::WindowsAndMessaging::REGISTER_NOTIFICATION_FLAGS;
use windows::Win32::UI::WindowsAndMessaging::RealGetWindowClassW;
use windows::Win32::UI::WindowsAndMessaging::RegisterClassW;
use windows::Win32::UI::WindowsAndMessaging::RegisterDeviceNotificationW;
use windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS;
use windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD;
use windows::Win32::UI::WindowsAndMessaging::SPI_GETACTIVEWINDOWTRACKING;
use windows::Win32::UI::WindowsAndMessaging::SPI_GETFOREGROUNDLOCKTIMEOUT;
use windows::Win32::UI::WindowsAndMessaging::SPI_SETACTIVEWINDOWTRACKING;
use windows::Win32::UI::WindowsAndMessaging::SPI_SETFOREGROUNDLOCKTIMEOUT;
use windows::Win32::UI::WindowsAndMessaging::SPIF_SENDCHANGE;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::Win32::UI::WindowsAndMessaging::SW_MAXIMIZE;
use windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE;
use windows::Win32::UI::WindowsAndMessaging::SW_NORMAL;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
use windows::Win32::UI::WindowsAndMessaging::SWP_ASYNCWINDOWPOS;
use windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE;
use windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
use windows::Win32::UI::WindowsAndMessaging::SWP_SHOWWINDOW;
use windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_ACTION;
use windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS;
use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows::Win32::UI::WindowsAndMessaging::SetLayeredWindowAttributes;
use windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW;
use windows::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows::Win32::UI::WindowsAndMessaging::ShowWindow;
use windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
use windows::Win32::UI::WindowsAndMessaging::WINDOW_LONG_PTR_INDEX;
use windows::Win32::UI::WindowsAndMessaging::WM_CLOSE;
use windows::Win32::UI::WindowsAndMessaging::WNDCLASSW;
use windows::Win32::UI::WindowsAndMessaging::WNDENUMPROC;
use windows::Win32::UI::WindowsAndMessaging::WS_DISABLED;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_NOACTIVATE;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST;
use windows::Win32::UI::WindowsAndMessaging::WS_POPUP;
use windows::Win32::UI::WindowsAndMessaging::WS_SYSMENU;
use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;
use windows::core::PCWSTR;
use windows::core::PWSTR;
use windows::core::Result as WindowsCrateResult;
use windows_core::BOOL;
use windows_core::HSTRING;

use crate::core::Rect;

use crate::DISPLAY_INDEX_PREFERENCES;
use crate::DUPLICATE_MONITOR_SERIAL_IDS;
use crate::MONITOR_INDEX_PREFERENCES;
use crate::WINDOW_HANDLING_BEHAVIOUR;
use crate::Window;
use crate::WindowHandlingBehaviour;
use crate::WindowManager;
use crate::container::Container;
use crate::monitor;
use crate::monitor::Monitor;
use crate::placement_lane;
use crate::ring::Ring;
use crate::set_window_position::SetWindowPosition;
use crate::windows_callbacks;

macro_rules! as_ptr {
    ($value:expr) => {
        $value as *mut core::ffi::c_void
    };
}

use crate::border_manager::Border;
pub(crate) use as_ptr;

pub enum WindowsResult<T, E> {
    Err(E),
    Ok(T),
}

macro_rules! impl_from_integer_for_windows_result {
    ( $( $integer_type:ty ),+ ) => {
        $(
            impl From<$integer_type> for WindowsResult<$integer_type, Error> {
                fn from(return_value: $integer_type) -> Self {
                    match return_value {
                        0 => Self::Err(std::io::Error::last_os_error().into()),
                        _ => Self::Ok(return_value),
                    }
                }
            }
        )+
    };
}

impl_from_integer_for_windows_result!(usize, isize, u16, u32, i32);

impl<T, E> From<WindowsResult<T, E>> for Result<T, E> {
    fn from(result: WindowsResult<T, E>) -> Self {
        match result {
            WindowsResult::Err(error) => Err(error),
            WindowsResult::Ok(ok) => Ok(ok),
        }
    }
}

pub trait ProcessWindowsCrateResult<T> {
    fn process(self) -> eyre::Result<T>;
}

macro_rules! impl_process_windows_crate_integer_wrapper_result {
    ( $($input:ty => $deref:ty),+ $(,)? ) => (
        paste::paste! {
            $(
                impl ProcessWindowsCrateResult<$deref> for $input {
                    fn process(self) -> eyre::Result<$deref> {
                        if self == $input(std::ptr::null_mut()) {
                            Err(std::io::Error::last_os_error().into())
                        } else {
                            Ok(self.0 as $deref)
                        }
                    }
                }
            )+
        }
    );
}

impl_process_windows_crate_integer_wrapper_result!(
    HWND => isize,
);

impl<T> ProcessWindowsCrateResult<T> for WindowsCrateResult<T> {
    fn process(self) -> eyre::Result<T> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(error.into()),
        }
    }
}

/// (HWND, owner captured before layout planning, projected rectangle).
pub(crate) type LauncherPeerPlacement = (isize, (u32, u32), Rect);

pub struct WindowsApi;

fn has_cloak_reason(flags: u32) -> bool {
    flags & (DWM_CLOAKED_APP | DWM_CLOAKED_SHELL | DWM_CLOAKED_INHERITED) != 0
}

#[test]
fn dwm_cloak_reasons_can_be_combined() {
    assert!(!has_cloak_reason(0));
    for reason in [DWM_CLOAKED_APP, DWM_CLOAKED_SHELL, DWM_CLOAKED_INHERITED] {
        assert!(has_cloak_reason(reason));
        assert!(has_cloak_reason(reason | DWM_CLOAKED_SHELL));
    }
}

#[cfg(test)]
std::thread_local! {
    pub(crate) static FIXTURE_FOREGROUND: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
}

pub(crate) enum ModifierRecovery {
    Park {
        x: i32,
        y: i32,
        origin: crate::park::ParkOrigin,
    },
    Layout(Rect),
}

#[derive(Clone)]
pub(crate) struct WindowPlacementAnimation {
    owner: (u32, u32),
    ticket: placement_lane::Animation,
}

// The native writer may run on a different thread (including a different DPI
// context). Capture these inputs when admitting the work, not on the writer.
fn native_placement<T>(
    hwnd: isize,
    owner: (u32, u32),
    write: impl FnOnce() -> eyre::Result<T> + Send + 'static,
) -> impl FnOnce() -> eyre::Result<T> + Send + 'static {
    let dpi = unsafe { GetThreadDpiAwarenessContext() }.0 as isize;
    move || {
        let previous = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT(dpi as _)) };
        let result = if owner.0 == 0 || WindowsApi::window_thread_process_id(hwnd) != owner {
            Err(eyre::eyre!("placement target changed: {hwnd}"))
        } else {
            write()
        };
        if !previous.0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(previous) };
        }
        result
    }
}

fn submit_placement(
    hwnd: isize,
    inline: bool,
    animation: Option<&WindowPlacementAnimation>,
    write: impl FnOnce() -> eyre::Result<()> + Send + 'static,
) -> eyre::Result<()> {
    let owner = animation.map_or_else(|| WindowsApi::window_thread_process_id(hwnd), |a| a.owner);
    enqueue_placement(hwnd, owner, inline, animation, write)
}

fn enqueue_placement(
    hwnd: isize,
    owner: (u32, u32),
    inline: bool,
    animation: Option<&WindowPlacementAnimation>,
    write: impl FnOnce() -> eyre::Result<()> + Send + 'static,
) -> eyre::Result<()> {
    placement_lane::dispatch(
        hwnd,
        inline,
        animation.map(|a| &a.ticket),
        native_placement(hwnd, owner, write),
        move |result| {
            if let Err(error) = result {
                tracing::debug!(hwnd, %error, "deferred native placement failed");
            }
        },
    )
    .unwrap_or(Ok(()))
}

impl WindowsApi {
    pub fn enum_display_monitors(
        callback: MONITORENUMPROC,
        callback_data_address: isize,
    ) -> eyre::Result<()> {
        unsafe { EnumDisplayMonitors(None, None, callback, LPARAM(callback_data_address)) }
            .ok()
            .process()
    }

    pub fn valid_hmonitors() -> eyre::Result<Vec<(String, isize)>> {
        Ok(win32_display_data::connected_displays_all()
            .flatten()
            .map(|d| {
                let name = d.device_name.trim_start_matches(r"\\.\").to_string();
                let name = name.split('\\').collect::<Vec<_>>()[0].to_string();

                (name, d.hmonitor)
            })
            .collect::<Vec<_>>())
    }

    pub(crate) fn monitor_device_ids(path: &str) -> (String, String) {
        let parts: Vec<_> = path.split('#').collect();
        if parts.len() < 4 || parts[1].is_empty() || parts[2].is_empty() {
            return ("UNKNOWN".into(), "UNKNOWN".into());
        }
        (parts[1].to_owned(), parts[1..parts.len() - 1].join("-"))
    }

    pub fn load_monitor_information(wm: &mut WindowManager) -> eyre::Result<()> {
        let mut complete = true;
        let all_displays = win32_display_data::connected_displays_all()
            .filter_map(|display| match display {
                Ok(display) => Some(display),
                Err(_) => {
                    complete = false;
                    None
                }
            })
            .collect::<Vec<_>>();
        wm.display_layout_inventory.clear();

        if complete {
            crate::monitor_reconciliator::record_duplicate_serials(&all_displays);
        }

        // Main used a successful row to select legacy config even when another
        // row failed. Count only for this read: partial collisions are not facts
        // about the lifetime of a serial, and aliases cannot select a handle.
        let mut startup_hints = HashMap::new();
        if !complete {
            let dupes = DUPLICATE_MONITOR_SERIAL_IDS.read();
            for row in &all_displays {
                if let Some(serial) = &row.serial_number_id
                    && !dupes.contains(serial)
                    && all_displays.iter().filter(|r| r.hmonitor == row.hmonitor).count() == 1
                    && all_displays.iter().filter(|r| r.serial_number_id.as_ref() == Some(serial)).count() == 1
                {
                    startup_hints.insert(row.hmonitor, serial.clone());
                }
            }
        }
        let mut attached = Vec::with_capacity(all_displays.len());
        for mut display in all_displays {
            let (device, device_id) = Self::monitor_device_ids(&display.device_path);
            if complete {
                // Count raw aliases even if legacy monitor allocation deduplicates
                // a device or suppresses a duplicate serial below.
                wm.display_layout_inventory
                    .push(crate::hypr::display_layout::Identity {
                        handle: display.hmonitor,
                        device: device_id.clone(),
                        serial: display.serial_number_id.clone(),
                    });
            } else {
                // A partial enumeration can create logical slots, but cannot
                // establish EDID ownership. Let a complete read bind the serial.
                display.serial_number_id = None;
            }

            let name = display.device_name.trim_start_matches(r"\\.\").to_string();
            let name = name.split('\\').collect::<Vec<_>>()[0].to_string();

            if let Some(id) = &display.serial_number_id {
                let dupes = DUPLICATE_MONITOR_SERIAL_IDS.read();
                if dupes.contains(id) {
                    display.serial_number_id = None;
                }
            }

            let mut monitor = monitor::new(
                display.hmonitor,
                display.size.into(),
                display.work_area_size.into(),
                name,
                device,
                device_id,
                display.serial_number_id,
            );
            monitor.startup_preference_serial = startup_hints.remove(&monitor.id);
            attached.push(monitor);
        }
        let _ = Self::append_attached_monitors(wm, attached, &[]);
        Ok(())
    }

    pub(crate) fn append_attached_monitors(
        wm: &mut WindowManager,
        attached: impl IntoIterator<Item = Monitor>,
        replaced_slots: &[usize],
    ) -> Vec<isize> {
        let monitors = &mut wm.monitors;
        let mut vacancies = replaced_slots.iter().copied();
        let mut added = Vec::new();
        for m in attached {
            if monitors.elements().iter().any(|live| {
                live.id == m.id
                    || (crate::hypr::display_layout::stable_id(&m.device_id)
                        && live.device_id == m.device_id)
            }) {
                continue;
            }
            added.push(m.id);
            // A count-neutral replacement fills the retired slots, so an
            // unaffected panel keeps its index as well as its workspace ring.
            if let Some(slot) = vacancies.next() {
                let slot = slot.min(monitors.elements().len());
                monitors.elements_mut().insert(slot, m);
                continue;
            }

            let mut index_preference = None;
            let monitor_index_preferences = MONITOR_INDEX_PREFERENCES.lock();
            for (index, monitor_size) in &*monitor_index_preferences {
                if m.size == *monitor_size {
                    index_preference = Option::from(index);
                }
            }

            let display_index_preferences = DISPLAY_INDEX_PREFERENCES.read();
            for (index, id) in &*display_index_preferences {
                if m.display_preference_match(id).is_some() {
                    index_preference = Option::from(index);
                }
            }

            if let Some(preference) = index_preference {
                while *preference >= monitors.elements().len() {
                    monitors.elements_mut().push_back(Monitor::placeholder());
                }

                let current_name = monitors
                    .elements_mut()
                    .get(*preference)
                    .map_or("", |m| &m.name);
                if current_name == "PLACEHOLDER" {
                    let _ = monitors.elements_mut().remove(*preference);
                    monitors.elements_mut().insert(*preference, m);
                } else {
                    monitors.elements_mut().insert(*preference, m);
                }
            } else {
                monitors.elements_mut().push_back(m);
            }
        }

        monitors.elements_mut().retain(|m| m.name.ne("PLACEHOLDER"));

        Self::rebuild_monitor_index_map(wm);
        added
    }

    pub(crate) fn rebuild_monitor_index_map(wm: &mut WindowManager) {
        let monitors = &wm.monitors;
        let monitor_usr_idx_map = &mut wm.monitor_usr_idx_map;
        *monitor_usr_idx_map = HashMap::new();
        let mut added_monitor_idxs = Vec::new();
        for (index, id) in &*DISPLAY_INDEX_PREFERENCES.read() {
            if let Some(m_idx) = monitors.elements().iter().position(|m| {
                m.display_preference_match(id).is_some()
            }) {
                monitor_usr_idx_map.insert(*index, m_idx);
                added_monitor_idxs.push(m_idx);
            }
        }

        let max_usr_idx = monitors
            .elements()
            .len()
            .max(monitor_usr_idx_map.keys().max().map_or(0, |v| *v));

        let mut available_usr_idxs = (0..max_usr_idx)
            .filter(|i| !monitor_usr_idx_map.contains_key(i))
            .collect::<Vec<_>>();

        let not_added_monitor_idxs = (0..monitors.elements().len())
            .filter(|i| !added_monitor_idxs.contains(i))
            .collect::<Vec<_>>();

        for i in not_added_monitor_idxs {
            if let Some(next_usr_idx) = available_usr_idxs.first() {
                monitor_usr_idx_map.insert(*next_usr_idx, i);
                available_usr_idxs.remove(0);
            } else if let Some(idx) = monitor_usr_idx_map.keys().max() {
                monitor_usr_idx_map.insert(*idx, i);
            }
        }
    }

    pub fn enum_windows(callback: WNDENUMPROC, callback_data_address: isize) -> eyre::Result<()> {
        unsafe { EnumWindows(callback, LPARAM(callback_data_address)) }.process()
    }

    pub fn load_workspace_information(monitors: &mut Ring<Monitor>) -> eyre::Result<()> {
        for monitor in monitors.elements_mut() {
            let monitor_name = monitor.name.clone();
            if let Some(workspace) = monitor.workspaces_mut().front_mut() {
                // EnumWindows will enumerate through windows on all monitors
                Self::enum_windows(
                    Some(windows_callbacks::enum_window),
                    workspace.containers_mut() as *mut VecDeque<Container> as isize,
                )?;

                // Ensure that the resize_dimensions Vec length matches the number of containers for
                // the potential later calls to workspace.remove_window later in this fn
                let len = workspace.containers().len();
                workspace.resize_dimensions.resize(len, None);

                // We have to prune each monitor's primary workspace of undesired windows here
                let mut windows_on_other_monitors = vec![];

                for container in workspace.containers_mut() {
                    for window in container.windows() {
                        if Self::monitor_name_from_window(window.hwnd)? != monitor_name {
                            windows_on_other_monitors.push(window.hwnd);
                        }
                    }
                }

                for hwnd in windows_on_other_monitors {
                    workspace.remove_window(hwnd)?;
                }
            }
        }

        Ok(())
    }

    pub fn allow_set_foreground_window(process_id: u32) -> eyre::Result<()> {
        unsafe { AllowSetForegroundWindow(process_id) }.process()
    }

    pub fn monitor_from_window(hwnd: isize) -> isize {
        // MONITOR_DEFAULTTONEAREST ensures that the return value will never be NULL
        // https://docs.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-monitorfromwindow
        unsafe { MonitorFromWindow(HWND(as_ptr!(hwnd)), MONITOR_DEFAULTTONEAREST) }.0 as isize
    }

    pub fn monitor_name_from_window(hwnd: isize) -> eyre::Result<String> {
        // MONITOR_DEFAULTTONEAREST ensures that the return value will never be NULL
        // https://docs.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-monitorfromwindow
        Ok(Self::monitor(
            unsafe { MonitorFromWindow(HWND(as_ptr!(hwnd)), MONITOR_DEFAULTTONEAREST) }.0 as isize,
        )?
        .name
        .to_string())
    }

    pub fn monitor_from_point(point: POINT) -> isize {
        // MONITOR_DEFAULTTONEAREST ensures that the return value will never be NULL
        // https://docs.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-monitorfromwindow
        unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) }.0 as isize
    }

    /// position window resizes the target window to the given layout, adjusting
    /// the layout to account for any window shadow borders (the window painted
    /// region will match layout on completion).
    pub fn position_window(
        hwnd: isize,
        layout: &Rect,
        top: bool,
        with_async_window_pos: bool,
    ) -> eyre::Result<()> {
        Self::finish_direct_placement(hwnd, layout, top, with_async_window_pos, false)
    }

    /// The named scratchpad's last window: finish its layout behind its restore,
    /// then attempt foreground only if this is still the current show intent.
    pub(crate) fn reserve_special_placement(
        hwnd: isize,
        layout: Rect,
        eligible: impl Fn() -> bool + Send + 'static,
    ) -> impl FnOnce() {
        let owner = Self::window_thread_process_id(hwnd);
        let write = native_placement(hwnd, owner, move || {
            Self::position_window_now(hwnd, &layout, true)?;
            if !eligible() {
                return Ok(());
            }
            Self::unlock_foreground();
            // The layout already raised this window. Do not post the general
            // helper's async SWP_SHOWWINDOW, which could overtake a later hide.
            if eligible() {
                unsafe { SetForegroundWindow(HWND(as_ptr!(hwnd))) }
                    .ok()
                    .process()?;
            }
            Ok(())
        });
        placement_lane::reserve(hwnd, true, move || {
            if let Err(error) = write() {
                tracing::debug!(hwnd, %error, "named special placement failed");
            }
        })
    }

    pub(crate) fn position_window_when_changed(
        hwnd: isize,
        layout: &Rect,
        top: bool,
    ) -> eyre::Result<()> {
        let layout = *layout;
        let inline = matches!(
            WINDOW_HANDLING_BEHAVIOUR.load(),
            WindowHandlingBehaviour::Sync
        );
        submit_placement(hwnd, inline, None, move || {
            if Self::window_rect(hwnd)? != layout {
                Self::position_window_now(hwnd, &layout, top)?;
            }
            Ok(())
        })
    }

    pub(crate) fn finish_direct_placement(
        hwnd: isize,
        layout: &Rect,
        top: bool,
        with_async_window_pos: bool,
        maximize_after: bool,
    ) -> eyre::Result<()> {
        // Preserve nonblocking admission for Async callers without posting a
        // native geometry request that the next same-HWND action cannot drain.
        let async_window_pos = with_async_window_pos
            && matches!(
                WINDOW_HANDLING_BEHAVIOUR.load(),
                WindowHandlingBehaviour::Async
            );

        let layout = *layout;
        submit_placement(hwnd, !async_window_pos, None, move || {
            Self::layout_then_maximize(hwnd, &layout, top, maximize_after)
        })
    }

    /// Nonblocking admission. The writer uses synchronous Win32 placement so a
    /// subsequent same-HWND write never races an already-posted geometry request.
    pub fn position_window_without_waiting(
        hwnd: isize,
        layout: &Rect,
        top: bool,
    ) -> eyre::Result<()> {
        let layout = *layout;
        submit_placement(hwnd, false, None, move || {
            Self::position_window_now(hwnd, &layout, top)
        })
    }

    pub(crate) fn animate_placement(hwnd: isize) -> WindowPlacementAnimation {
        WindowPlacementAnimation {
            owner: Self::window_thread_process_id(hwnd),
            ticket: placement_lane::animate(hwnd),
        }
    }

    pub(crate) fn place_animation(
        hwnd: isize,
        layout: &Rect,
        top: bool,
        animation: &WindowPlacementAnimation,
        inline: bool,
    ) -> eyre::Result<()> {
        if inline {
            Self::finish_movement_placement(hwnd, layout, top, animation, false)
        } else {
            let layout = *layout;
            submit_placement(hwnd, false, Some(animation), move || {
                Self::position_window_now(hwnd, &layout, top)
            })
        }
    }

    // Only MovementRenderDispatcher uses this wait, on its dedicated animation
    // thread. Do not accumulate frames while a recovery writer is stalled.
    pub(crate) fn finish_movement_placement(
        hwnd: isize,
        layout: &Rect,
        top: bool,
        animation: &WindowPlacementAnimation,
        maximize_after: bool,
    ) -> eyre::Result<()> {
        let layout = *layout;
        let write = native_placement(hwnd, animation.owner, move || {
            Self::layout_then_maximize(hwnd, &layout, top, maximize_after)
        });
        placement_lane::wait_for(hwnd, Some(&animation.ticket), write).unwrap_or(Ok(()))
    }

    fn layout_then_maximize(
        hwnd: isize,
        layout: &Rect,
        top: bool,
        maximize_after: bool,
    ) -> eyre::Result<()> {
        Self::position_window_now(hwnd, layout, top)?;
        if maximize_after {
            unsafe {
                let _ = ShowWindow(HWND(as_ptr!(hwnd)), SW_MAXIMIZE);
            }
        }
        Ok(())
    }

    /// Translate the raw outer origin without resizing the window or recalculating
    /// its non-client frame. Only the dedicated preview worker may await this turn.
    pub(crate) fn move_modifier_preview(
        hwnd: isize,
        owner: (u32, u32),
        x: i32,
        y: i32,
    ) -> eyre::Result<()> {
        placement_lane::wait(
            hwnd,
            native_placement(hwnd, owner, move || {
                Self::move_outer_origin_now(hwnd, x, y, true)
            }),
        )
    }

    pub(crate) fn resize_modifier_preview(
        hwnd: isize,
        owner: (u32, u32),
        rect: &Rect,
    ) -> eyre::Result<Rect> {
        let rect = *rect;
        placement_lane::wait(
            hwnd,
            native_placement(hwnd, owner, move || {
                Self::position_window_now(hwnd, &rect, false)?;
                // Read the actual (possibly constrained) frame in the same
                // native turn, before a queued retile can change the answer.
                Self::window_rect(hwnd)
            }),
        )
    }

    #[cfg(test)]
    pub(crate) fn move_window_synchronously(hwnd: isize, x: i32, y: i32) -> eyre::Result<()> {
        Self::move_modifier_preview(hwnd, Self::window_thread_process_id(hwnd), x, y)
    }

    pub(crate) fn reserve_park_placement(
        hwnd: isize,
        owner: (u32, u32),
        stale_repair: bool,
        inline: bool,
        place: impl FnOnce(&dyn Fn(i32, i32) -> eyre::Result<()>) -> eyre::Result<()> + Send + 'static,
        on_error: impl FnOnce() + Send + 'static,
    ) -> impl FnOnce() {
        let repair = stale_repair.then(|| crate::desktop_reveal::stale_repair_ticket(hwnd, owner));
        let write = native_placement(hwnd, owner, move || {
            if repair
                .as_ref()
                .is_some_and(|ticket| !Self::stale_repair_should_run(hwnd, owner, ticket))
            {
                // Release any provisional park bookkeeping without moving it.
                return Err(eyre::eyre!("stale presentation repair vetoed"));
            }
            place(&|x, y| {
                // The ledger callback can wait or persist a row after writer admission.
                if Self::window_thread_process_id(hwnd) != owner {
                    return Err(eyre::eyre!("park target changed: {hwnd}"));
                }
                let marker = if let Some(ticket) = repair.as_deref() {
                    if !Self::stale_repair_should_run(hwnd, owner, ticket) {
                        return Err(eyre::eyre!("stale presentation repair vetoed"));
                    }
                    Some(Window::begin_stale_hide_marker(hwnd, owner, ticket)
                        .ok_or_else(|| eyre::eyre!("stale presentation repair superseded"))?)
                } else { None };
                let moved = Self::move_outer_origin_now(hwnd, x, y, false);
                if let Some(inserted) = marker {
                    Window::finish_stale_hide_marker(hwnd, owner, inserted,
                        moved.is_ok() && crate::park::is_physically_parked(hwnd));
                }
                moved
            })
        });
        placement_lane::reserve(hwnd, inline, move || {
            if let Err(error) = write() {
                on_error();
                tracing::debug!(hwnd, %error, "park placement failed");
            }
        })
    }

    pub(crate) fn defer_modifier_repair(
        hwnd: isize,
        recovery: ModifierRecovery,
        completion: crate::hypr::binds::ModifierDragCompletion,
    ) -> eyre::Result<()> {
        use crate::window_manager_event::ModifierDragKind;
        let (ModifierDragKind::Move { owner } | ModifierDragKind::Resize { owner, .. }) = completion.1;
        enqueue_placement(hwnd, owner, false, None, move || {
            let _completion = completion;
            #[cfg(test)]
            crate::process_event::before_modifier_recovery(hwnd);
            match recovery {
                ModifierRecovery::Park { x, y, origin } => {
                    // A newer unpark can revoke a not-yet-applied park. If it
                    // never captured an origin, neither writer may strand it.
                    if origin.lock().is_none() {
                        return Ok(());
                    }
                    let mut rect = RECT::default();
                    unsafe {
                        GetWindowRect(HWND(as_ptr!(hwnd)), &mut rect)?;
                    }
                    if (rect.left, rect.top) != (x, y) {
                        Self::move_outer_origin_now(hwnd, x, y, false)?;
                    }
                    Ok(())
                }
                ModifierRecovery::Layout(layout) => Self::position_window_now(hwnd, &layout, false),
            }
        })
    }

    fn move_outer_origin_now(
        hwnd: isize,
        x: i32,
        y: i32,
        no_send_changing: bool,
    ) -> eyre::Result<()> {
        let mut flags = SetWindowPosition::NO_ACTIVATE
            | SetWindowPosition::NO_SIZE
            | SetWindowPosition::NO_Z_ORDER;
        if no_send_changing {
            flags |= SetWindowPosition::NO_SEND_CHANGING;
        }
        let position = Rect { left: x, top: y, ..Rect::default() };
        Self::set_window_pos(HWND(as_ptr!(hwnd)), &position, HWND_TOP, flags.bits())
    }

    /// No `submit_placement`: its ordinary path samples the *current* HWND owner.
    /// No deferred placement: a busy native writer cannot outlive this request.
    pub(crate) fn launcher_position(
        hwnd: isize,
        owner: (u32, u32),
        layout: &Rect,
        consent: &dyn Fn() -> bool,
    ) -> eyre::Result<()> {
        placement_lane::try_inline(hwnd, || {
            Self::position_window_owned_now(hwnd, layout, false, Some((owner, consent)))
        })
        .ok_or_else(|| eyre::eyre!("launcher placement lane busy"))?
    }

    /// The authenticated first float can center normally, but never via an
    /// ordinary submit that chooses a new owner or queues a deferred write.
    pub(crate) fn launcher_first_center(
        hwnd: isize,
        owner: (u32, u32),
        current: &dyn Fn() -> bool,
        centered_rect: impl FnOnce() -> eyre::Result<Rect>,
        commit: impl FnOnce(),
    ) -> eyre::Result<()> {
        placement_lane::try_inline(hwnd, || {
            if !current() {
                eyre::bail!("launcher float left before centering");
            }
            let layout = centered_rect()?;
            Self::position_window_owned_now(hwnd, &layout, true, Some((owner, current)))?;
            if !current() {
                eyre::bail!("launcher float left before membership");
            }
            commit();
            Ok(())
        }).ok_or_else(|| eyre::eyre!("launcher placement lane busy"))?
    }

    /// Stage the exact child and only the existing peer rectangles this layout
    /// would change. Hold their turns through readback or the one-shot inverse.
    /// Returns false for missing/replaced peer owners, so the caller can avoid
    /// running an ordinary layout against that same stale destination.
    pub(crate) fn launcher_first_tile(
        hwnd: isize,
        owner: (u32, u32),
        layout: Rect,
        peers: &[LauncherPeerPlacement],
        may_start: &dyn Fn() -> bool,
        consent: &dyn Fn() -> bool,
        on_target: &dyn Fn() -> bool,
        commit: impl FnOnce(&dyn Fn() -> bool) -> bool,
    ) -> eyre::Result<bool> {
        let mut hwnds = vec![hwnd];
        hwnds.extend(peers.iter().map(|&(peer, _, _)| peer));
        hwnds.sort_unstable();
        hwnds.dedup();
        if hwnds.len() != peers.len() + 1 {
            eyre::bail!("launcher layout has duplicate window membership");
        }
        let peer_current = |peer, owner: (u32, u32)| {
            owner.0 != 0 && owner.1 != 0 && Self::window_thread_process_id(peer) == owner
        };
        let peers_current = || peers.iter().all(|&(peer, owner, _)| peer_current(peer, owner));
        let peer_eligible = || on_target() && consent();
        placement_lane::try_inline_group(&hwnds, || {
            if !peers_current() {
                return Ok(false);
            }
            let mut inverse = Vec::with_capacity(peers.len());
            let applied = (|| -> eyre::Result<bool> {
                Self::position_window_owned_now(hwnd, &layout, false, Some((owner, &|| peers_current() && may_start())))?;
                if !peers_current() {
                    return Ok(false);
                }
                if !on_target() {
                    eyre::bail!("launcher tile did not reach the destination display");
                }
                for &(peer, peer_owner, next) in peers {
                    if !peer_current(peer, peer_owner) {
                        return Ok(false);
                    }
                    let before = Self::window_rect(peer)?;
                    if before != next {
                        if !peer_eligible() {
                            eyre::bail!("launcher tile left during peer placement");
                        }
                        Self::position_window_owned_with_attempt_now(
                            peer, &next, false, Some((peer_owner, &peer_eligible)),
                            || inverse.push((peer, peer_owner, before)),
                        )?;
                    }
                }
                Ok(true)
            })();
            let stale = std::cell::Cell::new(matches!(applied, Ok(false)) || (applied.is_err() && !peers_current()));
            let applied = applied.and_then(|ok| {
                // Once the commit owns any model state it needs, check peers
                // and then the child before publishing either tree or model.
                if ok && !commit(&|| {
                    stale.set(!peers_current());
                    !stale.get() && on_target() && consent()
                }) {
                    eyre::bail!("launcher tile left before membership");
                }
                Ok(ok)
            });
            let stale = stale.get();
            if applied.is_err() || stale {
                for (peer, peer_owner, before) in inverse.into_iter().rev() {
                    if peer_current(peer, peer_owner)
                        && let Err(error) = Self::position_window_owned_now(peer, &before, false, Some((peer_owner, &|| true)))
                    {
                        tracing::warn!(peer, %error, "could not restore launcher peer rectangle");
                    }
                }
                return if stale { Ok(false) } else { applied };
            }
            Ok(true)
        }).ok_or_else(|| eyre::eyre!("launcher layout lane busy"))?
    }

    fn position_window_now(hwnd: isize, layout: &Rect, top: bool) -> eyre::Result<()> {
        Self::position_window_owned_now(hwnd, layout, top, None)
    }

    fn position_window_owned_now(
        hwnd: isize,
        layout: &Rect,
        top: bool,
        expected: Option<((u32, u32), &dyn Fn() -> bool)>,
    ) -> eyre::Result<()> {
        Self::position_window_owned_with_attempt_now(hwnd, layout, top, expected, || {})
    }

    fn position_window_owned_with_attempt_now(
        hwnd: isize,
        layout: &Rect,
        top: bool,
        expected: Option<((u32, u32), &dyn Fn() -> bool)>,
        record_attempt: impl FnOnce(),
    ) -> eyre::Result<()> {
        let hwnd = HWND(as_ptr!(hwnd));

        let mut flags = SetWindowPosition::NO_ACTIVATE
            | SetWindowPosition::NO_SEND_CHANGING
            | SetWindowPosition::NO_COPY_BITS
            | SetWindowPosition::FRAME_CHANGED;

        // If the request is to place the window on top, then HWND_TOP will take
        // effect, otherwise pass NO_Z_ORDER that will cause set_window_pos to
        // ignore the z-order paramter.

        if !top {
            flags |= SetWindowPosition::NO_Z_ORDER;
        }

        let shadow_rect = Self::shadow_rect(hwnd).unwrap_or_default();
        let rect = Rect {
            left: layout.left + shadow_rect.left,
            top: layout.top + shadow_rect.top,
            right: layout.right + shadow_rect.right,
            bottom: layout.bottom + shadow_rect.bottom,
        };

        // Note: earlier code had set HWND_TOPMOST here, but we should not do
        // that. HWND_TOPMOST is a sticky z-order change, rather than a regular
        // z-order reordering. Programs will use TOPMOST themselves to do things
        // such as making sure that their tool windows or dialog pop-ups are
        // above their main window. If any such windows are unmanaged, they must
        // still remian topmost, so we set HWND_TOP here, which will cause the
        // managed window to come to the front, but if the managed window has a
        // child that is TOPMOST it will still be rendered above, in the proper
        // order expected by the application. It's also important to understand
        // that TOPMOST is somewhat viral, in that when you set a window to
        // TOPMOST all of its owned windows are also made TOPMOST.
        // See https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos#remarks
        if expected.is_some_and(|(owner, eligible)| {
            !eligible()
                || owner.0 == 0
                || owner.1 == 0
                || Self::window_thread_process_id(hwnd.0 as isize) != owner
        }) {
            eyre::bail!("launcher native placement no longer eligible");
        }
        // The inverse belongs to an attempted SetWindowPos, even if it
        // reports failure, not to a request refused before the native call.
        record_attempt();
        Self::set_window_pos(hwnd, &rect, HWND_TOP, flags.bits())
    }

    pub fn bring_window_to_top(hwnd: isize) -> eyre::Result<()> {
        unsafe { BringWindowToTop(HWND(as_ptr!(hwnd))) }.process()
    }

    /// Raise the window to the top of the Z order, but do not activate or focus
    /// it. Use raise_and_focus_window to activate and focus a window.
    pub fn raise_window(hwnd: isize) -> eyre::Result<()> {
        let mut flags = SetWindowPosition::NO_MOVE
            | SetWindowPosition::NO_SIZE
            | SetWindowPosition::NO_ACTIVATE
            | SetWindowPosition::SHOW_WINDOW;

        if matches!(
            WINDOW_HANDLING_BEHAVIOUR.load(),
            WindowHandlingBehaviour::Async
        ) {
            flags |= SetWindowPosition::ASYNC_WINDOW_POS;
        }

        let position = HWND_TOP;
        Self::set_window_pos(
            HWND(as_ptr!(hwnd)),
            &Rect::default(),
            position,
            flags.bits(),
        )
    }

    /// Lower the window to the bottom of the Z order, but do not activate or focus
    /// it.
    pub fn lower_window(hwnd: isize) -> eyre::Result<()> {
        let mut flags = SetWindowPosition::NO_MOVE
            | SetWindowPosition::NO_SIZE
            | SetWindowPosition::NO_ACTIVATE
            | SetWindowPosition::SHOW_WINDOW;

        if matches!(
            WINDOW_HANDLING_BEHAVIOUR.load(),
            WindowHandlingBehaviour::Async
        ) {
            flags |= SetWindowPosition::ASYNC_WINDOW_POS;
        }

        let position = HWND_BOTTOM;
        Self::set_window_pos(
            HWND(as_ptr!(hwnd)),
            &Rect::default(),
            position,
            flags.bits(),
        )
    }

    pub fn set_border_pos(hwnd: isize, layout: &Rect, position: isize) -> eyre::Result<()> {
        let mut flags = SetWindowPosition::NO_SEND_CHANGING
            | SetWindowPosition::NO_ACTIVATE
            | SetWindowPosition::NO_REDRAW
            | SetWindowPosition::SHOW_WINDOW;

        if matches!(
            WINDOW_HANDLING_BEHAVIOUR.load(),
            WindowHandlingBehaviour::Async
        ) {
            flags |= SetWindowPosition::ASYNC_WINDOW_POS;
        }

        Self::set_window_pos(
            HWND(as_ptr!(hwnd)),
            layout,
            HWND(as_ptr!(position)),
            flags.bits(),
        )
    }

    /// set_window_pos calls SetWindowPos without any accounting for Window decorations.
    fn set_window_pos(hwnd: HWND, layout: &Rect, position: HWND, flags: u32) -> eyre::Result<()> {
        unsafe {
            SetWindowPos(
                hwnd,
                Option::from(position),
                layout.left,
                layout.top,
                layout.right,
                layout.bottom,
                SET_WINDOW_POS_FLAGS(flags),
            )
        }
        .process()
    }

    /// move_windows calls MoveWindow, but cannot be called with async window pos, so it might hang
    pub fn move_window(hwnd: isize, layout: &Rect, repaint: bool) -> eyre::Result<()> {
        let layout = *layout;
        submit_placement(hwnd, true, None, move || {
            let hwnd = HWND(as_ptr!(hwnd));
            let shadow_rect = Self::shadow_rect(hwnd).unwrap_or_default();
            let rect = Rect {
                left: layout.left + shadow_rect.left,
                top: layout.top + shadow_rect.top,
                right: layout.right + shadow_rect.right,
                bottom: layout.bottom + shadow_rect.bottom,
            };
            unsafe { MoveWindow(hwnd, rect.left, rect.top, rect.right, rect.bottom, repaint) }
                .process()
        })
    }

    pub fn show_window(hwnd: isize, command: SHOW_WINDOW_CMD) {
        // Restore/minimize/maximize can change the raw rectangle. They must not
        // be left in a native async queue ahead of (or behind) recovery.
        Self::reserve_show_window(hwnd, command, true)();
    }

    pub(crate) fn reserve_show_window(
        hwnd: isize,
        command: SHOW_WINDOW_CMD,
        may_inline: bool,
    ) -> impl FnOnce() {
        Self::reserve_show_window_owned(hwnd, None, command, may_inline)
    }

    pub(crate) fn reserve_show_window_owned(
        hwnd: isize,
        owner: Option<(u32, u32)>,
        command: SHOW_WINDOW_CMD,
        may_inline: bool,
    ) -> impl FnOnce() {
        Self::reserve_show_window_with_owner(hwnd, owner, command, may_inline, owner.is_some())
    }

    pub(crate) fn reserve_show_window_for_owner(
        hwnd: isize,
        command: SHOW_WINDOW_CMD,
        may_inline: bool,
        owner: Option<(u32, u32)>,
    ) -> impl FnOnce() {
        Self::reserve_show_window_with_owner(hwnd, owner, command, may_inline, false)
    }

    fn reserve_show_window_with_owner(
        hwnd: isize,
        owner: Option<(u32, u32)>,
        command: SHOW_WINDOW_CMD,
        may_inline: bool,
        stale_repair: bool,
    ) -> impl FnOnce() {
        let inline = may_inline
            && matches!(
                WINDOW_HANDLING_BEHAVIOUR.load(),
                WindowHandlingBehaviour::Sync
            );
        use windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE;
        Self::reserve_visibility(hwnd, owner, inline, stale_repair, move |repair| {
            let marker = if let Some((owner, ticket)) = repair {
                let Some(inserted) = Window::begin_stale_hide_marker(hwnd, owner, ticket) else { return; };
                Some(inserted)
            } else { None };
            // BOOL reports the prior visibility, not operation success.
            unsafe {
                let _ = ShowWindow(HWND(as_ptr!(hwnd)), command);
            }
            if let (Some((owner, _)), Some(inserted)) = (repair, marker) {
                let applied = if command == SW_MINIMIZE { Self::is_iconic(hwnd) }
                    else { !Self::is_window_visible(hwnd) };
                Window::finish_stale_hide_marker(hwnd, owner, inserted, applied);
            }
        })
    }

    /// Unlike ShowWindow(SW_HIDE/SW_SHOWNORMAL) and parking, this changes only
    /// visibility. Use the same ordered HWND lane as ordinary visibility.
    pub(crate) fn reserve_desktop_visibility(
        hwnd: isize,
        owner: (u32, u32),
        show: bool,
        inline: bool,
        visit: Option<std::num::NonZeroU64>,
        turn: Option<crate::desktop_settlement::Turn>,
        done: impl FnOnce(crate::desktop_settlement::Visibility) + Send + 'static,
    ) -> impl FnOnce() {
        Self::reserve_desktop_visibility_guarded(
            hwnd, owner, show, inline, visit, turn, false, done,
        )
    }

    pub(crate) fn reserve_desktop_visibility_guarded(
        hwnd: isize,
        owner: (u32, u32),
        show: bool,
        inline: bool,
        visit: Option<std::num::NonZeroU64>,
        turn: Option<crate::desktop_settlement::Turn>,
        repair: bool,
        done: impl FnOnce(crate::desktop_settlement::Visibility) + Send + 'static,
    ) -> impl FnOnce() {
        use crate::desktop_settlement::Visibility;

        use windows::Win32::UI::WindowsAndMessaging::{
            SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
        };
        let repair = repair.then(|| crate::desktop_reveal::stale_repair_ticket(hwnd, owner));
        let write = native_placement(hwnd, owner, move || {
            if repair
                .as_ref()
                .is_some_and(|ticket| !Self::stale_repair_should_run(hwnd, owner, ticket))
            {
                // This reassert did not hide; the original inverse remains.
                return Ok(Visibility::Failed);
            }
            let foreground_turn = visit.filter(|&id| {
                crate::desktop_foreground::enter(id, hwnd, Self::foreground_window().ok())
            });
            let visibility = if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            if Self::window_thread_process_id(hwnd) != owner {
                if let Some(id) = foreground_turn {
                    crate::desktop_foreground::finish(id, false, None);
                }
                return Ok(Visibility::OwnerRetired);
            }
            let result = unsafe {
                SetWindowPos(
                    HWND(as_ptr!(hwnd)),
                    None,
                    0,
                    0,
                    0,
                    0,
                    visibility
                        | SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOACTIVATE
                        | SWP_NOZORDER
                        | SWP_NOOWNERZORDER,
                )
            }
            .process();

            let applied = result.is_ok() && Self::is_window_visible(hwnd) == show;
            if let Some(id) = foreground_turn {
                let after = Self::foreground_window().ok().filter(|&target| {
                    Self::is_window_visible(target) && WindowManager::desktop_foreground_app(target)
                });
                crate::desktop_foreground::finish(id, applied, after);
            }
            if Self::window_thread_process_id(hwnd) != owner {
                return Ok(Visibility::OwnerRetired);
            }
            if let Err(error) = result {
                tracing::warn!(hwnd = hwnd, %error, "desktop reveal visibility failed");
                Ok(Visibility::Failed)
            } else if applied {
                Ok(Visibility::Applied)
            } else {
                tracing::warn!(
                    hwnd = hwnd,
                    "desktop reveal native write did not reach requested visibility"
                );
                Ok(Visibility::Failed)
            }
        });
        placement_lane::reserve(hwnd, inline && turn.is_none(), move || {
            if let Some(turn) = &turn {
                turn.enter();
            }
            let outcome = write().unwrap_or(Visibility::OwnerRetired);
            done(outcome);
            if let Some(turn) = turn {
                turn.finish(outcome);
            }
        })
    }

    pub(crate) fn reserve_cloak_window_owned(
        hwnd: isize,
        owner: Option<(u32, u32)>,
        flags: i32,
        inline: bool,
    ) -> impl FnOnce() {
        Self::reserve_cloak_window_with_owner(hwnd, owner, flags, inline, owner.is_some())
    }

    pub(crate) fn reserve_cloak_window_for_owner(
        hwnd: isize,
        flags: i32,
        inline: bool,
        owner: Option<(u32, u32)>,
    ) -> impl FnOnce() {
        Self::reserve_cloak_window_with_owner(hwnd, owner, flags, inline, false)
    }

    fn reserve_cloak_window_with_owner(
        hwnd: isize,
        owner: Option<(u32, u32)>,
        flags: i32,
        inline: bool,
        stale_repair: bool,
    ) -> impl FnOnce() {
        Self::reserve_visibility(hwnd, owner, inline, stale_repair, move |repair| {
            let mut marker = None;
            crate::com::set_cloak_if(HWND(as_ptr!(hwnd)), 1, flags, || {
                if let Some((owner, ticket)) = repair {
                    if !Self::stale_repair_should_run(hwnd, owner, ticket) {
                        return false;
                    }
                    marker = Window::begin_stale_hide_marker(hwnd, owner, ticket);
                    marker.is_some()
                } else {
                    owner.is_none_or(|expected| Self::window_thread_process_id(hwnd) == expected)
                }
            });
            if let (Some((owner, _)), Some(inserted)) = (repair, marker) {
                Window::finish_stale_hide_marker(hwnd, owner, inserted,
                    Window::from(hwnd).is_cloaked().unwrap_or(false));
            }
        })
    }

    fn reserve_visibility(
        hwnd: isize,
        owner: Option<(u32, u32)>,
        inline: bool,
        stale_repair: bool,
        write: impl FnOnce(Option<((u32, u32), &std::sync::atomic::AtomicBool)>) + Send + 'static,
    ) -> impl FnOnce() {
        let owner = owner.unwrap_or_else(|| Self::window_thread_process_id(hwnd));
        // A launcher inverse owns the same HWND but must not inherit the stale-hide veto.
        let repair = stale_repair.then(|| crate::desktop_reveal::stale_repair_ticket(hwnd, owner));
        let write = native_placement(hwnd, owner, move || {
            if repair
                .as_ref()
                .is_none_or(|ticket| Self::stale_repair_should_run(hwnd, owner, ticket))
            {
                write(repair.as_deref().map(|ticket| (owner, ticket)));
            }
            Ok(())
        });
        placement_lane::reserve(hwnd, inline, move || {
            if let Err(error) = write() {
                tracing::debug!(hwnd, %error, "native visibility placement failed");
            }
        })
    }

    fn stale_repair_should_run(
        hwnd: isize,
        owner: (u32, u32),
        ticket: &std::sync::atomic::AtomicBool,
    ) -> bool {
        crate::desktop_reveal::stale_repair_can_run(
            (hwnd, owner),
            Some(ticket),
            Self::live_repair_foreground,
        ) && Self::window_thread_process_id(hwnd) == owner
    }

    pub(crate) fn live_repair_foreground() -> crate::desktop_reveal::RepairForeground {
        use crate::desktop_reveal::RepairForeground;

        let first = Self::foreground_window().ok().filter(|&hwnd| hwnd != 0);
        let sampled = match first {
            Some(hwnd) if Self::is_window_visible(hwnd) && !Self::is_iconic(hwnd) => {
                let owner = Self::window_thread_process_id(hwnd);
                if owner.0 == 0 || owner.1 == 0 {
                    RepairForeground::Indeterminate
                } else {
                    RepairForeground::Present((hwnd, owner))
                }
            }
            _ => RepairForeground::Absent,
        };
        // Even a hidden, minimized or null first read may have lost foreground
        // to the window we are about to hide. Only a stable pair can authorize it.
        let second = Self::foreground_window().ok().filter(|&hwnd| hwnd != 0);
        if first == second {
            sampled
        } else {
            RepairForeground::Indeterminate
        }
    }

    pub fn minimize_window(hwnd: isize) {
        Self::show_window(hwnd, SW_MINIMIZE);
    }

    fn post_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> eyre::Result<()> {
        unsafe { PostMessageW(Option::from(hwnd), message, wparam, lparam) }.process()
    }

    pub fn close_window(hwnd: isize) -> eyre::Result<()> {
        if Self::post_message(HWND(as_ptr!(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0)).is_err() {
            bail!("could not close window");
        }

        Ok(())
    }

    pub fn hide_window(hwnd: isize) {
        Self::show_window(hwnd, SW_HIDE);
    }

    pub fn restore_window(hwnd: isize) {
        Self::show_window(hwnd, SW_SHOWNOACTIVATE);
    }

    pub fn unmaximize_window(hwnd: isize) {
        Self::show_window(hwnd, SW_NORMAL);
    }

    pub fn maximize_window(hwnd: isize) {
        Self::show_window(hwnd, SW_MAXIMIZE);
    }

    pub fn foreground_window() -> eyre::Result<isize> {
        #[cfg(test)]
        if let Some(hwnd) = FIXTURE_FOREGROUND.get() {
            return Ok(hwnd);
        }
        // GetForegroundWindow answers null when nothing holds the foreground (right after login, a console
        // session, a test process); that is not a failure, but `process()` reports it as "os error 0" and
        // callers that only compare window handles got an error where "no window" was the answer.
        Ok(unsafe { GetForegroundWindow() }.0 as isize)
    }

    pub(crate) fn launcher_input_tick() -> Option<u32> {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut input = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        unsafe { GetLastInputInfo(&mut input) }.as_bool().then_some(input.dwTime)
    }

    // One foreground attempt only. No posted SWP_SHOWWINDOW and no later focus worker.
    pub(crate) fn activate_launcher_window(hwnd: isize, eligible: impl Fn() -> bool) -> bool {
        if !eligible() { return false; }
        crate::hypr::special::ordinary_focus_requested();
        Self::unlock_foreground();
        eligible() && unsafe { SetForegroundWindow(HWND(as_ptr!(hwnd))) }.as_bool()
    }

    pub fn raise_and_focus_window(hwnd: isize) -> eyre::Result<()> {
        crate::hypr::special::ordinary_focus_requested();
        Self::unlock_foreground();
        unsafe {
            // Error ignored, as the operation is not always necessary.
            let _ = SetWindowPos(
                HWND(as_ptr!(hwnd)),
                Option::from(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
            )
            .process();
            SetForegroundWindow(HWND(as_ptr!(hwnd)))
        }
        .ok()
        .process()
    }

    fn unlock_foreground() {
        let event = [INPUT {
            r#type: INPUT_MOUSE,
            ..Default::default()
        }];

        unsafe {
            // Send an input event to our own process first so that we pass the
            // foreground lock check
            SendInput(&event, size_of::<INPUT>() as i32);
        }
    }

    #[allow(dead_code)]
    pub fn top_window() -> eyre::Result<isize> {
        unsafe { GetTopWindow(None)? }.process()
    }

    pub fn desktop_window() -> eyre::Result<isize> {
        unsafe { GetDesktopWindow() }.process()
    }

    #[allow(dead_code)]
    pub fn next_window(hwnd: isize) -> eyre::Result<isize> {
        unsafe { GetWindow(HWND(as_ptr!(hwnd)), GW_HWNDNEXT)? }.process()
    }

    pub fn alt_tab_windows() -> eyre::Result<Vec<Window>> {
        let mut hwnds = vec![];
        Self::enum_windows(
            Some(windows_callbacks::alt_tab_windows),
            &mut hwnds as *mut Vec<Window> as isize,
        )?;

        Ok(hwnds)
    }

    #[allow(dead_code)]
    pub fn top_visible_window() -> eyre::Result<isize> {
        let hwnd = Self::top_window()?;
        let mut next_hwnd = hwnd;

        while next_hwnd != 0 {
            if Self::is_window_visible(next_hwnd) {
                return Ok(next_hwnd);
            }

            next_hwnd = Self::next_window(next_hwnd)?;
        }

        bail!("could not find next window")
    }

    /// GetWindowRect and SetWindowPos both use the outer origin, including the invisible resize frame.
    pub(crate) fn window_outer_origin(hwnd: isize) -> eyre::Result<POINT> {
        let mut rect = RECT::default();
        unsafe { GetWindowRect(HWND(as_ptr!(hwnd)), &mut rect) }.process()?;
        Ok(POINT { x: rect.left, y: rect.top })
    }

    pub fn window_rect(hwnd: isize) -> eyre::Result<Rect> {
        let mut rect = unsafe { std::mem::zeroed() };

        if Self::dwm_get_window_attribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rect).is_ok() {
            // TODO(raggi): once we declare DPI awareness, we will need to scale the rect.
            // let window_scale = unsafe { GetDpiForWindow(hwnd) };
            // let system_scale = unsafe { GetDpiForSystem() };
            // Ok(Rect::from(rect).scale(system_scale.try_into()?, window_scale.try_into()?))
            Ok(Rect::from(rect))
        } else {
            unsafe { GetWindowRect(HWND(as_ptr!(hwnd)), &mut rect) }.process()?;
            Ok(Rect::from(rect))
        }
    }

    /// shadow_rect computes the offset of the shadow position of the window to
    /// the window painted region. The four values in the returned Rect can be
    /// added to a position rect to compute a size for set_window_pos that will
    /// fill the target area, ignoring shadows.
    fn shadow_rect(hwnd: HWND) -> eyre::Result<Rect> {
        let window_rect = Self::window_rect(hwnd.0 as isize)?;

        let mut srect = Default::default();
        unsafe { GetWindowRect(hwnd, &mut srect) }.process()?;
        let shadow_rect = Rect::from(srect);

        Ok(Rect {
            left: shadow_rect.left - window_rect.left,
            top: shadow_rect.top - window_rect.top,
            right: shadow_rect.right - window_rect.right,
            bottom: shadow_rect.bottom - window_rect.bottom,
        })
    }

    pub fn round_rect(hdc: HDC, rect: &Rect, border_radius: i32) {
        unsafe {
            // TODO: error handling
            let _ = RoundRect(
                hdc,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                border_radius,
                border_radius,
            );
        }
    }
    pub fn rectangle(hdc: HDC, rect: &Rect) {
        unsafe {
            // TODO: error handling
            let _ = Rectangle(hdc, rect.left, rect.top, rect.right, rect.bottom);
        }
    }
    fn set_cursor_pos(x: i32, y: i32) -> eyre::Result<()> {
        unsafe { SetCursorPos(x, y) }.process()
    }

    pub fn cursor_pos() -> eyre::Result<POINT> {
        let mut cursor_pos = POINT::default();
        unsafe { GetCursorPos(&mut cursor_pos) }.process()?;

        Ok(cursor_pos)
    }

    pub fn window_from_point(point: POINT) -> eyre::Result<isize> {
        unsafe { WindowFromPoint(point) }.process()
    }

    pub fn window_at_cursor_pos() -> eyre::Result<isize> {
        Self::window_from_point(Self::cursor_pos()?)
    }

    pub fn center_cursor_in_rect(rect: &Rect) -> eyre::Result<()> {
        // Layout Rect stores width and height, not Win32 RECT's absolute edges.
        Self::set_cursor_pos(rect.left + rect.right / 2, rect.top + rect.bottom / 2)
    }

    pub fn window_thread_process_id(hwnd: isize) -> (u32, u32) {
        let mut process_id: u32 = 0;

        // Behaviour is undefined if an invalid HWND is given
        // https://docs.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowthreadprocessid
        let thread_id = unsafe {
            GetWindowThreadProcessId(
                HWND(as_ptr!(hwnd)),
                Option::from(std::ptr::addr_of_mut!(process_id)),
            )
        };

        (process_id, thread_id)
    }

    pub fn current_process_id() -> u32 {
        unsafe { GetCurrentProcessId() }
    }

    pub fn process_id_to_session_id() -> eyre::Result<u32> {
        let process_id = Self::current_process_id();
        let mut session_id = 0;

        unsafe {
            if ProcessIdToSessionId(process_id, &mut session_id).is_err() {
                bail!("could not determine current session id")
            }
        }

        Ok(session_id)
    }

    #[cfg(target_pointer_width = "64")]
    fn set_window_long_ptr_w(
        hwnd: HWND,
        index: WINDOW_LONG_PTR_INDEX,
        new_value: isize,
    ) -> eyre::Result<()> {
        Result::from(WindowsResult::from(unsafe {
            SetWindowLongPtrW(hwnd, index, new_value)
        }))
        .map(|_| {})
    }

    #[cfg(target_pointer_width = "32")]
    fn set_window_long_ptr_w(
        hwnd: HWND,
        index: WINDOW_LONG_PTR_INDEX,
        new_value: i32,
    ) -> eyre::Result<()> {
        Result::from(WindowsResult::from(unsafe {
            SetWindowLongPtrW(hwnd, index, new_value)
        }))
        .map(|_| {})
    }

    #[cfg(target_pointer_width = "64")]
    pub fn gwl_style(hwnd: isize) -> eyre::Result<isize> {
        Self::window_long_ptr_w(HWND(as_ptr!(hwnd)), GWL_STYLE)
    }

    #[cfg(target_pointer_width = "32")]
    pub fn gwl_style(hwnd: isize) -> eyre::Result<i32> {
        Self::window_long_ptr_w(HWND(as_ptr!(hwnd)), GWL_STYLE)
    }

    #[cfg(target_pointer_width = "64")]
    pub fn gwl_ex_style(hwnd: isize) -> eyre::Result<isize> {
        Self::window_long_ptr_w(HWND(as_ptr!(hwnd)), GWL_EXSTYLE)
    }

    #[cfg(target_pointer_width = "32")]
    pub fn gwl_ex_style(hwnd: isize) -> eyre::Result<i32> {
        Self::window_long_ptr_w(HWND(as_ptr!(hwnd)), GWL_EXSTYLE)
    }

    #[cfg(target_pointer_width = "64")]
    fn window_long_ptr_w(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX) -> eyre::Result<isize> {
        // Can return 0, which does not always mean that an error has occurred
        // https://docs.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowlongptrw
        unsafe {
            SetLastError(WIN32_ERROR(0));
            let result = GetWindowLongPtrW(hwnd, index);

            if result != 0 {
                Ok(result)
            } else {
                let last_error = GetLastError();
                if last_error == WIN32_ERROR(0) {
                    Ok(0)
                } else {
                    Err(std::io::Error::from_raw_os_error(last_error.0 as i32).into())
                }
            }
        }
    }

    #[cfg(target_pointer_width = "32")]
    fn window_long_ptr_w(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX) -> eyre::Result<i32> {
        // Can return 0, which does not always mean that an error has occurred
        // https://docs.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowlongptrw
        unsafe {
            SetLastError(WIN32_ERROR(0));
            let result = GetWindowLongPtrW(hwnd, index);

            if result != 0 {
                Ok(result)
            } else {
                let last_error = GetLastError();
                if last_error == WIN32_ERROR(0) {
                    Ok(0)
                } else {
                    Err(std::io::Error::from_raw_os_error(last_error.0 as i32).into())
                }
            }
        }
    }

    #[cfg(target_pointer_width = "64")]
    pub fn update_style(hwnd: isize, new_value: isize) -> eyre::Result<()> {
        Self::set_window_long_ptr_w(HWND(as_ptr!(hwnd)), GWL_STYLE, new_value)
    }

    #[cfg(target_pointer_width = "32")]
    pub fn update_style(hwnd: isize, new_value: i32) -> eyre::Result<()> {
        Self::set_window_long_ptr_w(HWND(as_ptr!(hwnd)), GWL_STYLE, new_value)
    }

    #[cfg(target_pointer_width = "64")]
    pub fn update_ex_style(hwnd: isize, new_value: isize) -> eyre::Result<()> {
        Self::set_window_long_ptr_w(HWND(as_ptr!(hwnd)), GWL_EXSTYLE, new_value)
    }

    #[cfg(target_pointer_width = "32")]
    pub fn update_ex_style(hwnd: isize, new_value: i32) -> eyre::Result<()> {
        Self::set_window_long_ptr_w(HWND(as_ptr!(hwnd)), GWL_EXSTYLE, new_value)
    }

    pub fn window_text_w(hwnd: isize) -> eyre::Result<String> {
        let mut text: [u16; 512] = [0; 512];
        match WindowsResult::from(unsafe { GetWindowTextW(HWND(as_ptr!(hwnd)), &mut text) }) {
            WindowsResult::Ok(len) => {
                let length = usize::try_from(len)?;
                Ok(String::from_utf16(&text[..length])?)
            }
            WindowsResult::Err(error) => Err(error),
        }
    }

    fn open_process(
        access_rights: PROCESS_ACCESS_RIGHTS,
        inherit_handle: bool,
        process_id: u32,
    ) -> eyre::Result<HANDLE> {
        unsafe { OpenProcess(access_rights, inherit_handle, process_id) }.process()
    }

    pub fn close_process(handle: HANDLE) -> eyre::Result<()> {
        unsafe { CloseHandle(handle) }.process()
    }

    pub fn process_handle(process_id: u32) -> eyre::Result<HANDLE> {
        Self::open_process(PROCESS_QUERY_INFORMATION, false, process_id)
    }

    pub fn exe_path(handle: HANDLE) -> eyre::Result<String> {
        let mut len = 260_u32;
        let mut path: Vec<u16> = vec![0; len as usize];
        let text_ptr = path.as_mut_ptr();

        unsafe {
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(text_ptr), &mut len)
        }
        .process()?;

        Ok(String::from_utf16(&path[..len as usize])?)
    }

    /// How long ago a process started
    pub fn process_age(process_id: u32) -> Option<std::time::Duration> {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
        use windows::Win32::System::Threading::GetProcessTimes;

        let handle = Self::open_process(
            windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            process_id,
        )
        .ok()?;
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        let times = unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) };
        let _ = Self::close_process(handle);
        times.ok()?;

        let now = unsafe { GetSystemTimeAsFileTime() };
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        // FILETIME counts 100ns intervals
        Some(std::time::Duration::from_nanos(
            ticks(now).saturating_sub(ticks(created)) * 100,
        ))
    }

    pub fn exe(handle: HANDLE) -> eyre::Result<String> {
        Ok(Self::exe_path(handle)?
            .split('\\')
            .next_back()
            .ok_or_eyre("there is no last element")?
            .to_string())
    }

    pub fn real_window_class_w(hwnd: isize) -> eyre::Result<String> {
        const BUF_SIZE: usize = 512;
        let mut class: [u16; BUF_SIZE] = [0; BUF_SIZE];

        let len = Result::from(WindowsResult::from(unsafe {
            RealGetWindowClassW(HWND(as_ptr!(hwnd)), &mut class)
        }))?;

        Ok(String::from_utf16(&class[0..len as usize])?)
    }

    pub fn dwm_get_window_attribute<T>(
        hwnd: isize,
        attribute: DWMWINDOWATTRIBUTE,
        value: &mut T,
    ) -> eyre::Result<()> {
        unsafe {
            DwmGetWindowAttribute(
                HWND(as_ptr!(hwnd)),
                attribute,
                (value as *mut T).cast(),
                u32::try_from(std::mem::size_of::<T>())?,
            )?;
        }

        Ok(())
    }

    pub fn is_window_cloaked(hwnd: isize) -> eyre::Result<bool> {
        let mut cloaked: u32 = 0;
        Self::dwm_get_window_attribute(hwnd, DWMWA_CLOAKED, &mut cloaked)?;

        Ok(has_cloak_reason(cloaked))
    }

    pub fn is_window(hwnd: isize) -> bool {
        unsafe { IsWindow(Option::from(HWND(as_ptr!(hwnd)))) }.into()
    }

    pub fn is_window_visible(hwnd: isize) -> bool {
        unsafe { IsWindowVisible(HWND(as_ptr!(hwnd))) }.into()
    }

    pub fn is_iconic(hwnd: isize) -> bool {
        unsafe { IsIconic(HWND(as_ptr!(hwnd))) }.into()
    }

    pub fn is_zoomed(hwnd: isize) -> bool {
        unsafe { IsZoomed(HWND(as_ptr!(hwnd))) }.into()
    }

    pub fn monitor_info_w(hmonitor: HMONITOR) -> eyre::Result<MONITORINFOEXW> {
        let mut ex_info = MONITORINFOEXW::default();
        ex_info.monitorInfo.cbSize = u32::try_from(std::mem::size_of::<MONITORINFOEXW>())?;
        unsafe { GetMonitorInfoW(hmonitor, &mut ex_info.monitorInfo) }
            .ok()
            .process()?;

        Ok(ex_info)
    }

    pub fn monitor_device_path(hmonitor: isize) -> Option<String> {
        for display in win32_display_data::connected_displays_all().flatten() {
            if display.hmonitor == hmonitor {
                return Some(display.device_path.clone());
            }
        }

        None
    }

    pub fn monitor(hmonitor: isize) -> eyre::Result<Monitor> {
        for mut display in win32_display_data::connected_displays_all().flatten() {
            if display.hmonitor == hmonitor {
                let path = display.device_path;

                let (device, device_id) = if path.is_empty() {
                    (String::from("UNKNOWN"), String::from("UNKNOWN"))
                } else {
                    let mut split: Vec<_> = path.split('#').collect();
                    split.remove(0);
                    split.remove(split.len() - 1);
                    let device = split[0].to_string();
                    let device_id = split.join("-");
                    (device, device_id)
                };

                let name = display.device_name.trim_start_matches(r"\\.\").to_string();
                let name = name.split('\\').collect::<Vec<_>>()[0].to_string();

                if let Some(id) = &display.serial_number_id {
                    let dupes = DUPLICATE_MONITOR_SERIAL_IDS.read();
                    if dupes.contains(id) {
                        display.serial_number_id = None;
                    }
                }

                let monitor = monitor::new(
                    hmonitor,
                    display.size.into(),
                    display.work_area_size.into(),
                    name,
                    device,
                    device_id,
                    display.serial_number_id,
                );

                return Ok(monitor);
            }
        }

        bail!("could not find device_id for hmonitor: {hmonitor}");
    }

    pub fn set_process_dpi_awareness_context() -> eyre::Result<()> {
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
            .process()
    }

    #[allow(dead_code)]
    pub fn system_parameters_info_w(
        action: SYSTEM_PARAMETERS_INFO_ACTION,
        ui_param: u32,
        pv_param: *mut c_void,
        update_flags: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    ) -> eyre::Result<()> {
        unsafe { SystemParametersInfoW(action, ui_param, Option::from(pv_param), update_flags) }
            .process()
    }

    #[tracing::instrument]
    pub fn foreground_lock_timeout() -> eyre::Result<()> {
        let mut value: u32 = 0;

        Self::system_parameters_info_w(
            SPI_GETFOREGROUNDLOCKTIMEOUT,
            0,
            std::ptr::addr_of_mut!(value).cast(),
            SPIF_SENDCHANGE,
        )?;

        tracing::info!("current value of ForegroundLockTimeout is {value}");

        if value != 0 {
            tracing::info!(
                "updating value of ForegroundLockTimeout to {value} in order to enable keyboard-driven focus updating"
            );

            // Windows refuses this too while another app owns the foreground
            Self::unlock_foreground();
            Self::system_parameters_info_w(
                SPI_SETFOREGROUNDLOCKTIMEOUT,
                0,
                std::ptr::null_mut::<c_void>(),
                SPIF_SENDCHANGE,
            )?;

            Self::system_parameters_info_w(
                SPI_GETFOREGROUNDLOCKTIMEOUT,
                0,
                std::ptr::addr_of_mut!(value).cast(),
                SPIF_SENDCHANGE,
            )?;

            tracing::info!("updated value of ForegroundLockTimeout is now {value}");
        }

        Ok(())
    }

    #[allow(dead_code)]
    pub fn focus_follows_mouse() -> eyre::Result<bool> {
        let mut is_enabled: BOOL = unsafe { std::mem::zeroed() };

        Self::system_parameters_info_w(
            SPI_GETACTIVEWINDOWTRACKING,
            0,
            std::ptr::addr_of_mut!(is_enabled).cast(),
            SPIF_SENDCHANGE,
        )?;

        Ok(is_enabled.into())
    }

    #[allow(dead_code)]
    pub fn enable_focus_follows_mouse() -> eyre::Result<()> {
        #[allow(clippy::manual_dangling_ptr)]
        Self::system_parameters_info_w(
            SPI_SETACTIVEWINDOWTRACKING,
            0,
            1 as *mut c_void,
            SPIF_SENDCHANGE,
        )
    }

    #[allow(dead_code)]
    pub fn disable_focus_follows_mouse() -> eyre::Result<()> {
        Self::system_parameters_info_w(
            SPI_SETACTIVEWINDOWTRACKING,
            0,
            std::ptr::null_mut::<c_void>(),
            SPIF_SENDCHANGE,
        )
    }

    pub fn module_handle_w() -> eyre::Result<HMODULE> {
        unsafe { GetModuleHandleW(None) }.process()
    }

    pub fn create_solid_brush(colour: u32) -> HBRUSH {
        unsafe { CreateSolidBrush(COLORREF(colour)) }
    }

    pub fn register_class_w(window_class: &WNDCLASSW) -> eyre::Result<u16> {
        Result::from(WindowsResult::from(unsafe { RegisterClassW(window_class) }))
    }

    pub fn dpi_for_monitor(hmonitor: isize) -> eyre::Result<f32> {
        let mut dpi_x = u32::default();
        let mut dpi_y = u32::default();

        unsafe {
            GetDpiForMonitor(
                HMONITOR(as_ptr!(hmonitor)),
                MDT_EFFECTIVE_DPI,
                std::ptr::addr_of_mut!(dpi_x),
                std::ptr::addr_of_mut!(dpi_y),
            )
        }
        .process()?;

        #[allow(clippy::cast_precision_loss)]
        Ok(dpi_y as f32 / 96.0)
    }

    pub fn monitors_have_same_dpi(hmonitor_a: isize, hmonitor_b: isize) -> eyre::Result<bool> {
        let dpi_a = Self::dpi_for_monitor(hmonitor_a)?;
        let dpi_b = Self::dpi_for_monitor(hmonitor_b)?;

        Ok((dpi_a - dpi_b).abs() < f32::EPSILON)
    }

    pub fn round_corners(hwnd: isize) -> eyre::Result<()> {
        let round = DWMWCP_ROUND;

        unsafe {
            DwmSetWindowAttribute(
                HWND(as_ptr!(hwnd)),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::addr_of!(round).cast(),
                4,
            )
        }
        .process()
    }

    /// Aether (Hyprland's decoration:rounding): 0 = system default, 1 = square, 2 = round, 3 = small round
    pub fn set_corner_preference(hwnd: isize, preference: i32) -> eyre::Result<()> {
        unsafe {
            DwmSetWindowAttribute(
                HWND(as_ptr!(hwnd)),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::addr_of!(preference).cast(),
                4,
            )
        }
        .process()
    }

    pub fn set_window_accent(hwnd: isize, color: Option<u32>) -> eyre::Result<()> {
        let col_ref = COLORREF(color.unwrap_or(DWMWA_COLOR_NONE));
        unsafe {
            DwmSetWindowAttribute(
                HWND(as_ptr!(hwnd)),
                DWMWA_BORDER_COLOR,
                std::ptr::addr_of!(col_ref).cast(),
                4,
            )
        }
        .process()
    }

    pub fn create_border_window(
        name: PCWSTR,
        instance: isize,
        border: *mut Border,
    ) -> eyre::Result<isize> {
        unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                name,
                name,
                WS_POPUP | WS_SYSMENU,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                Option::from(HINSTANCE(as_ptr!(instance))),
                Some(border as _),
            )?
        }
        .process()
    }

    pub fn set_transparent(hwnd: isize, alpha: u8) -> eyre::Result<()> {
        unsafe {
            #[allow(clippy::cast_sign_loss)]
            SetLayeredWindowAttributes(
                HWND(as_ptr!(hwnd)),
                COLORREF(-1i32 as u32),
                alpha,
                LWA_ALPHA,
            )?;
        }

        Ok(())
    }

    pub fn get_transparent(hwnd: isize) -> eyre::Result<u8> {
        unsafe {
            let mut alpha: u8 = u8::default();
            let mut color_ref = COLORREF(-1i32 as u32);
            let mut flags = LWA_ALPHA;
            GetLayeredWindowAttributes(
                HWND(as_ptr!(hwnd)),
                Some(std::ptr::addr_of_mut!(color_ref)),
                Some(std::ptr::addr_of_mut!(alpha)),
                Some(std::ptr::addr_of_mut!(flags)),
            )?;
            Ok(alpha)
        }
    }

    pub fn create_hidden_window(name: PCWSTR, instance: isize) -> eyre::Result<isize> {
        unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                name,
                name,
                WS_DISABLED,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                Option::from(HINSTANCE(as_ptr!(instance))),
                None,
            )?
        }
        .process()
    }

    pub fn register_power_setting_notification(
        hwnd: isize,
        guid: &windows_core::GUID,
        flags: REGISTER_NOTIFICATION_FLAGS,
    ) -> WindowsCrateResult<HPOWERNOTIFY> {
        unsafe { RegisterPowerSettingNotification(HANDLE::from(HWND(as_ptr!(hwnd))), guid, flags) }
    }

    pub fn register_device_notification(
        hwnd: isize,
        mut filter: DEV_BROADCAST_DEVICEINTERFACE_W,
        flags: REGISTER_NOTIFICATION_FLAGS,
    ) -> WindowsCrateResult<HDEVNOTIFY> {
        unsafe {
            let state_ptr: *const c_void = &mut filter as *mut _ as *const c_void;
            RegisterDeviceNotificationW(HANDLE::from(HWND(as_ptr!(hwnd))), state_ptr, flags)
        }
    }

    pub fn invalidate_rect(hwnd: isize, rect: Option<&Rect>, erase: bool) -> bool {
        let rect = rect.map(|rect| &rect.rect() as *const RECT);
        unsafe { InvalidateRect(Option::from(HWND(as_ptr!(hwnd))), rect, erase) }.as_bool()
    }

    pub fn alt_is_pressed() -> bool {
        let state = unsafe { GetKeyState(i32::from(VK_MENU.0)) };
        #[allow(clippy::cast_sign_loss)]
        let actual = (state as u16) & 0x8000;
        actual != 0
    }

    pub fn lbutton_is_pressed() -> bool {
        let state = unsafe { GetKeyState(i32::from(VK_LBUTTON.0)) };
        #[allow(clippy::cast_sign_loss)]
        let actual = (state as u16) & 0x8000;
        actual != 0
    }

    pub fn left_click() -> u32 {
        let inputs = [
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_LEFTDOWN,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_LEFTUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];

        #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
        unsafe {
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32)
        }
    }

    pub fn wts_register_session_notification(hwnd: isize) -> eyre::Result<()> {
        unsafe { WTSRegisterSessionNotification(HWND(as_ptr!(hwnd)), 1) }.process()
    }

    pub fn set_wallpaper(path: &Path, hmonitor: isize) -> eyre::Result<()> {
        let path = path.canonicalize()?;

        let wallpaper: IDesktopWallpaper =
            unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)? };

        let wallpaper_path = HSTRING::from(path.to_str().unwrap_or_default());
        unsafe {
            wallpaper.SetPosition(DWPOS_FILL)?;
        }

        let monitor_id = if let Some(path) = Self::monitor_device_path(hmonitor) {
            PCWSTR::from_raw(HSTRING::from(path).as_ptr())
        } else {
            PCWSTR::null()
        };

        // Set the wallpaper
        unsafe {
            wallpaper.SetWallpaper(monitor_id, PCWSTR::from_raw(wallpaper_path.as_ptr()))?;
        }
        Ok(())
    }

    pub fn get_wallpaper(hmonitor: isize) -> eyre::Result<String> {
        let wallpaper: IDesktopWallpaper =
            unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)? };

        let monitor_id = if let Some(path) = Self::monitor_device_path(hmonitor) {
            PCWSTR::from_raw(HSTRING::from(path).as_ptr())
        } else {
            PCWSTR::null()
        };

        // Set the wallpaper
        unsafe {
            wallpaper
                .GetWallpaper(monitor_id)
                .and_then(|pwstr| pwstr.to_string().map_err(|e| e.into()))
        }
        .process()
    }
}
