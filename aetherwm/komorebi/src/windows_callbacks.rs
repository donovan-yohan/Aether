use std::collections::VecDeque;

use crate::border_manager;
use crate::container::Container;
use crate::window::RuleDebug;
use crate::window::Window;
use crate::window_manager_event::WindowManagerEvent;
use crate::windows_api::WindowsApi;
use crate::winevent::WinEvent;
use crate::winevent_listener;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::WPARAM;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::WindowsAndMessaging::GA_ROOT;
use windows::Win32::UI::WindowsAndMessaging::GetAncestor;
use windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE;
use windows::Win32::UI::WindowsAndMessaging::GWL_STYLE;
use windows::Win32::UI::WindowsAndMessaging::GetWindowLongW;
use windows::Win32::UI::WindowsAndMessaging::OBJID_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::SendNotifyMessageW;
use windows::Win32::UI::WindowsAndMessaging::WS_CHILD;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_NOACTIVATE;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW;
use windows_core::BOOL;

pub extern "system" fn enum_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let containers = unsafe { &mut *(lparam.0 as *mut VecDeque<Container>) };

    let is_visible = WindowsApi::is_window_visible(hwnd.0 as isize);
    let is_window = WindowsApi::is_window(hwnd.0 as isize);
    let is_minimized = WindowsApi::is_iconic(hwnd.0 as isize);
    let is_maximized = WindowsApi::is_zoomed(hwnd.0 as isize);

    if is_visible && is_window && !is_minimized {
        let window = Window::from(hwnd);

        if let Ok(should_manage) = window.should_manage(None, &mut RuleDebug::default())
            && should_manage
        {
            if is_maximized {
                WindowsApi::restore_window(window.hwnd);
            }

            let mut container = Container::default();
            container.windows_mut().push_back(window);
            containers.push_back(container);
        }
    }

    true.into()
}

pub extern "system" fn alt_tab_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let windows = unsafe { &mut *(lparam.0 as *mut Vec<Window>) };

    let is_visible = WindowsApi::is_window_visible(hwnd.0 as isize);
    let is_window = WindowsApi::is_window(hwnd.0 as isize);
    let is_minimized = WindowsApi::is_iconic(hwnd.0 as isize);

    if is_visible && is_window && !is_minimized {
        let window = Window::from(hwnd);

        if let Ok(should_manage) = window.should_manage(None, &mut RuleDebug::default())
            && should_manage
        {
            windows.push(window);
        }
    }

    true.into()
}

fn has_filtered_style(hwnd: HWND) -> bool {
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 };
    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 };

    style & WS_CHILD.0 != 0
        || ex_style & WS_EX_TOOLWINDOW.0 != 0
        || ex_style & WS_EX_NOACTIVATE.0 != 0
}

pub extern "system" fn win_event_hook(
    _h_win_event_hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    dwms_event_time: u32,
) {
    if id_object != OBJID_WINDOW.0 {
        return;
    }

    let window = Window::from(hwnd);

    let winevent = match WinEvent::try_from(event) {
        Ok(event) => event,
        Err(_) => return,
    };

    // Ignore chooser activity before foreground/reveal accounting and startup
    // close rules. Ordinary dialogs owned by other executables stay untouched.
    if matches!(winevent, WinEvent::SystemForeground | WinEvent::ObjectShow | WinEvent::ObjectNameChange)
        && crate::hypr::open_floating::is_chooser_window(window.hwnd)
    {
        return;
    }

    // this forwards the message to the window's border when it moves or is destroyed
    // see border_manager/border.rs
    if matches!(
        winevent,
        WinEvent::ObjectLocationChange | WinEvent::ObjectDestroy
    ) && !has_filtered_style(hwnd)
    {
        let border_info = border_manager::window_border(hwnd.0 as isize);

        if let Some(border_info) = border_info {
            unsafe {
                let _ = SendNotifyMessageW(
                    border_info.hwnd(),
                    event,
                    WPARAM(0),
                    LPARAM(hwnd.0 as isize),
                );
            }
        }
    }

    // sometimes the border focus state and colors don't get updated because this event comes too
    // slow for the value of GetForegroundWindow to be up to date by the time it is inspected in
    // the border manager to determine if a window show have its border show as "focused"
    //
    // so here we can just fire another event at the border manager when the system has finally
    // registered the new foreground window and this time the correct border colors will be applied
    if matches!(winevent, WinEvent::SystemForeground) {
        if crate::desktop_reveal::observes_app_input()
            && crate::window_manager::WindowManager::desktop_foreground_app(window.hwnd)
            && window.is_visible()
            && (!crate::desktop_reveal::managed_presentation()
                || WindowsApi::foreground_window().ok() == Some(window.hwnd))
        {
            crate::desktop_foreground::observe_app(window.hwnd);
        }
        if !has_filtered_style(hwnd) {
            border_manager::send_notification(Some(hwnd.0 as isize));
        }
    }

    // Retained role: name-change driven rules may close before mapping an event.
    if winevent == WinEvent::ObjectNameChange
        && window.closes_at_app_start()
    {
        tracing::info!("closing {} as it opened itself at application start", window.hwnd);
        let _ = window.close();
        return;
    }

    let event_type = match WindowManagerEvent::from_win_event(winevent, window) {
        None => {
            tracing::trace!(
                "Unhandled WinEvent: {winevent} (hwnd: {}, exe: {}, title: {}, class: {})",
                window.hwnd,
                window.exe().unwrap_or_default(),
                window.title().unwrap_or_default(),
                window.class().unwrap_or_default()
            );

            return;
        }
        Some(event) => event,
    };
    let event_type = observe_top_level(event_type, id_child, dwms_event_time, || unsafe {
        GetTickCount64()
    });
    if matches!(event_type, WindowManagerEvent::Show(WinEvent::ObjectShow, _))
        || matches!(event_type, WindowManagerEvent::TopLevelObservation(WinEvent::ObjectShow, ..))
            && !crate::desktop_reveal::managed_presentation()
    {
        if window.closes_at_app_start() {
            tracing::info!("closing {} as it opened itself at application start", window.hwnd);
            let _ = window.close();
            return;
        }
    }

    winevent_listener::event_tx()
        .send(event_type)
        .expect("could not send message on winevent_listener::event_tx");
}

pub(crate) fn observe_top_level(
    event: WindowManagerEvent,
    child: i32,
    event_time: u32,
    uptime: impl FnOnce() -> u64,
) -> WindowManagerEvent {
    if let (WindowManagerEvent::Show(kind @ (WinEvent::ObjectShow | WinEvent::ObjectNameChange), window)
        | WindowManagerEvent::FocusChange(kind @ (WinEvent::SystemForeground | WinEvent::ObjectFocus), window)) = event
        && (child == 0 || matches!(kind, WinEvent::ObjectFocus | WinEvent::ObjectNameChange))
        && unsafe { GetAncestor(window.hwnd(), GA_ROOT) } == window.hwnd()
    {
        let owner = WindowsApi::window_thread_process_id(window.hwnd);
        let activation = if kind == WinEvent::SystemForeground
            && owner.0 != 0
            && crate::desktop_reveal::managed_presentation()
            && WindowsApi::foreground_window().ok() == Some(window.hwnd)
        {
            crate::desktop_reveal::observe_native_foreground(window.hwnd, owner, event_time, uptime())
        } else {
            0
        };
        return WindowManagerEvent::TopLevelObservation(kind, window, owner, activation);
    }
    event
}
