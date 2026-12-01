//! Aether: overview. Zooms out from the current workspace to every workspace of every monitor,
//! side by side, with live window thumbnails (like Hyprland's expo / niri's overview). Click a
//! workspace or a window to zoom into it; Escape, a right click or the overview key again zooms
//! back into where you were.
//!
//! Drag an ordinary tiled window onto another workspace to send it without following it.
//! Like the workspace animations, it uses a topmost overlay with DWM thumbnails; only a
//! valid drop sends a real window move. Windows of hidden workspaces are parked off-screen
//! (see `park.rs`) where DWM keeps drawing them, so their thumbnails are live too.

use crate::DATA_DIR;
use crate::core::Rect;
use crate::core::SocketMessage;
use crate::hypr::looks::overview_motion;
use crate::modifier_drag_route::unique_monitor_index;
use crate::overview_motion::bounded_pose;
use crate::window_manager::WindowManager;
use crate::window_manager_event::WindowManagerEvent;
use crate::windows_api::WindowsApi;
use crate::workspace::Workspace;

#[path = "overview_gesture.rs"]
mod gesture;
use gesture::{Action, Gesture};

use crossbeam_channel::Receiver;
use crossbeam_channel::Sender;
use lazy_static::lazy_static;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::Write;
use std::num::NonZeroU64;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;
use uds_windows::UnixStream;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::LRESULT;
use windows::Win32::Foundation::POINT;
use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::WPARAM;
use windows::Win32::Graphics::Dwm::DWM_THUMBNAIL_PROPERTIES;
use windows::Win32::Graphics::Dwm::DWM_TNP_OPACITY;
use windows::Win32::Graphics::Dwm::DWM_TNP_RECTDESTINATION;
use windows::Win32::Graphics::Dwm::DWM_TNP_RECTSOURCE;
use windows::Win32::Graphics::Dwm::DWM_TNP_SOURCECLIENTAREAONLY;
use windows::Win32::Graphics::Dwm::DWM_TNP_VISIBLE;
use windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows::Win32::Graphics::Dwm::DwmRegisterThumbnail;
use windows::Win32::Graphics::Dwm::DwmUnregisterThumbnail;
use windows::Win32::Graphics::Dwm::DwmUpdateThumbnailProperties;
use windows::Win32::Graphics::Gdi::BeginPaint;
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Graphics::Gdi::EndPaint;
use windows::Win32::Graphics::Gdi::FillRect;
use windows::Win32::Graphics::Gdi::FrameRect;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::Graphics::Gdi::PAINTSTRUCT;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Input::KeyboardAndMouse::SetCapture;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_LEFT;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RIGHT;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;
use windows::Win32::UI::WindowsAndMessaging::CreateWindowExW;
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;
use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
use windows::Win32::UI::WindowsAndMessaging::DispatchMessageW;
use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST;
use windows::Win32::UI::WindowsAndMessaging::MSG;
use windows::Win32::UI::WindowsAndMessaging::PM_REMOVE;
use windows::Win32::UI::WindowsAndMessaging::PeekMessageW;
use windows::Win32::UI::WindowsAndMessaging::SPI_GETCLIENTAREAANIMATION;
use windows::Win32::UI::WindowsAndMessaging::SWP_SHOWWINDOW;
use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows::Win32::UI::WindowsAndMessaging::TranslateMessage;
use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN;
use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL;
use windows::Win32::UI::WindowsAndMessaging::WM_PAINT;
use windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN;
use windows::Win32::UI::WindowsAndMessaging::WNDCLASSW;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST;
use windows::Win32::UI::WindowsAndMessaging::WS_POPUP;
use windows::Win32::UI::WindowsAndMessaging::{WM_CANCELMODE, WM_CAPTURECHANGED};
use windows::core::BOOL;
use windows::core::w;

const GAP: i32 = 28;
/// Thumb::workspace of the full-screen wallpaper behind the cards
const BACKDROP: usize = usize::MAX;
/// how much the backdrop wallpaper dims when zoomed out (0-255, over the dark background)
const BACKDROP_DIM: f64 = 90.0;
const BACKGROUND: u32 = 0x0014_1010; // COLORREF is 0x00BBGGRR
const HIGHLIGHT: u32 = 0x00FF_FFFF;

/// A window as the overview draws it: its frame rect when its workspace is shown
#[derive(Clone, Debug)]
pub struct WindowView {
    pub hwnd: isize,
    pub rect: Rect,
    move_owner: Option<(u32, u32)>,
}

#[derive(Clone, Debug)]
pub struct WorkspaceView {
    pub windows: Vec<WindowView>,
    pub focused: Option<isize>,
    route: Option<WorkspaceRoute>,
    numbered_selection: Option<WorkspaceRoute>,
}

#[derive(Clone, Debug)]
pub struct MonitorView {
    /// the monitor with keyboard focus (gets the keys while the overview is open)
    pub focused: bool,
    pub size: Rect,
    pub work_area: Rect,
    pub focused_workspace: usize,
    pub workspaces: Vec<WorkspaceView>,
    numbered: bool,
}

enum Job {
    Toggle(Vec<MonitorView>),
}

enum Input {
    Press(isize, POINT),
    Motion(isize, POINT, bool),
    Release(isize, POINT),
    LostCapture,
    Cancel,
    /// mouse wheel: (overlay, wheel delta, cursor in overlay coordinates)
    Wheel(isize, i32, POINT),

    /// left / right (arrows, H/L, A/D): move the highlight to the previous / next workspace
    Step(isize, i32),
    /// Enter / Space: open the highlighted workspace
    Choose(isize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WorkspaceRoute {
    monitor: isize,
    identity: NonZeroU64,
}

#[derive(Clone, Copy, Debug)]
struct DragSource {
    hwnd: isize,
    owner: (u32, u32),
    route: WorkspaceRoute,
}

/// Internal, one-shot release intent; it is not an IPC or subscriber payload.
#[derive(Clone, Copy, Debug)]
pub struct OverviewDrop {
    source: DragSource,
    target: WorkspaceRoute,
}

impl OverviewDrop {
    pub(crate) const fn hwnd(self) -> isize {
        self.source.hwnd
    }
}

fn accepts_drop(workspace: &Workspace) -> bool {
    workspace.tile
        && workspace.monocle_container.is_none()
        && workspace.maximized_window.is_none()
        && workspace.preselected_container_idx.is_none()
        && workspace.promotion_swap_container_idx.is_none()
        && !crate::hypr::launch_workspace::reserves_for_launcher(workspace)
}

impl WorkspaceRoute {
    fn resolve(self, wm: &WindowManager) -> Option<(usize, usize)> {
        self.resolve_live(wm, true)
    }

    fn resolve_live(self, wm: &WindowManager, for_drop: bool) -> Option<(usize, usize)> {
        let m = unique_monitor_index(wm.monitors().iter().map(|monitor| monitor.id), self.monitor)?;
        let monitor = &wm.monitors()[m];
        if monitor.desktop_reveal.is_active()
            || crate::hypr::special::overlays_monitor(m, self.monitor)
            || crate::animation::workspace::is_switching_workspace(self.monitor)
        {
            return None;
        }
        let numbered = crate::hypr::numbered_workspaces();
        let w = monitor.workspaces().iter().enumerate().position(|(w, workspace)| {
            let identity = if numbered {
                if !monitor.shows_numbered_workspace(m, w) {
                    return false;
                }
                workspace.numbered_overview_identity.get()
            } else {
                workspace.drag_route_identity.get()
            };
            identity == Some(self.identity) && (!for_drop || accepts_drop(workspace))
        })?;
        Some((m, w))
    }
}

fn select_numbered_workspace(route: WorkspaceRoute, window: Option<isize>) -> bool {
    crate::hypr::ipc::with_overview_wm(|wm| {
        let Some((m, slot)) = route.resolve_live(wm, false) else { return false };
        if wm.process_command(SocketMessage::FocusMonitorWorkspaceNumber(m, slot), std::io::sink()).is_err() {
            return false;
        }
        if wm.focused_monitor_idx() != m || wm.monitors()[m].focused_workspace_idx() != slot {
            return false;
        }
        if let Some(hwnd) = window
            && wm.monitors()[m].workspaces()[slot].contains_window(hwnd)
        {
            unsafe { let _ = SetForegroundWindow(HWND(hwnd as _)); }
        }
        true
    })
}

/// Apply one release under the WM lock, after revalidating both live workspace incarnations.
pub(crate) fn commit_drop(wm: &mut WindowManager, intent: OverviewDrop) -> bool {
    commit_drop_with_foreground(wm, intent, || WindowsApi::foreground_window().ok())
}

fn commit_drop_with_foreground(
    wm: &mut WindowManager,
    intent: OverviewDrop,
    foreground: impl FnOnce() -> Option<isize>,
) -> bool {
    let Some((sm, sw)) = intent.source.route.resolve(wm) else {
        return false;
    };
    let Some((tm, tw)) = intent.target.resolve(wm) else {
        return false;
    };
    if (sm, sw) == (tm, tw) {
        return false;
    }

    let window = crate::Window {
        hwnd: intent.hwnd(),
    };
    let source = &wm.monitors()[sm].workspaces()[sw];
    let target = &wm.monitors()[tm].workspaces()[tw];
    let Some(index) = source.containers().iter().position(|container| {
        !container.locked
            && container.windows().len() == 1
            && container.contains_window(window.hwnd)
    }) else {
        return false;
    };
    if target.contains_managed_window(window.hwnd)
        || window.has_desktop_visibility()
        || !WindowsApi::is_window(window.hwnd)
        || (window.is_miminized() && !crate::HIDDEN_HWNDS.lock().contains(&window.hwnd))
        || WindowsApi::window_thread_process_id(window.hwnd) != intent.source.owner
    {
        return false;
    }

    let source_shown = wm.monitors()[sm].focused_workspace_idx() == sw;
    // A shown destination would need one ordered place-and-reveal operation.
    // The ordinary inverse unparks at the old coordinates, so don't admit it.
    if wm.monitors()[tm].focused_workspace_idx() == tw || foreground() == Some(window.hwnd) {
        return false;
    }
    // Receipts issued for the old route must not follow the new membership.
    crate::desktop_reveal::route_changed();
    let source = &mut wm.monitors_mut()[sm].workspaces_mut()[sw];
    let keep_focus = source
        .focused_container()
        .and_then(|c| c.focused_window())
        .map(|w| w.hwnd);
    let Some(container) = source.remove_container(index) else {
        return false;
    };
    let settle_foreground =
        crate::desktop_reveal::begin_overview_drop_fence(window.hwnd, intent.source.owner);
    if let Some(kept) = keep_focus.and_then(|hwnd| source.container_idx_for_window(hwnd)) {
        source.focus_container(kept);
    }

    let target = &mut wm.monitors_mut()[tm].workspaces_mut()[tw];
    let keep_focus = target.focused_container_idx();
    let index = target.containers().len();
    target.insert_container_at_idx(index, container);
    if index > 0 {
        target.focus_container(keep_focus);
    }

    // Match the ordinary workspace visibility backend (including Park for live thumbnails).
    // Hidden-to-hidden transfers need no native visibility write at all.
    if source_shown && WindowsApi::window_thread_process_id(window.hwnd) == intent.source.owner {
        window.hide_with_border(true);
    }
    let offset = wm.work_area_offset;
    if source_shown && let Err(error) = wm.monitors_mut()[sm].update_focused_workspace(offset) {
        tracing::warn!(%error, "retile after overview drop failed");
    }
    wm.tidy_dynamic_workspaces();
    wm.update_known_hwnds();
    let finish = move || settle_foreground(unsafe { GetTickCount64() });
    if source_shown {
        // Hide can defer behind an earlier HWND write. Close the fence on
        // that lane, not when the WM merely returns from admitting the hide.
        crate::placement_lane::after_pending(window.hwnd, finish);
    } else {
        finish();
    }
    true
}

lazy_static! {
    static ref INPUT: Mutex<Vec<Input>> = Mutex::new(vec![]);
    static ref CAPTURED: Mutex<Option<(isize, POINT, bool)>> = Mutex::new(None);
    static ref DROP_TARGET: Mutex<Option<(isize, usize)>> = Mutex::new(None);
    /// overlay -> (tile rects in overlay coordinates, index of the highlighted tile)
    static ref PAINT: Mutex<HashMap<isize, (Vec<RECT>, usize)>> = Mutex::new(HashMap::new());
}

static OVERVIEW: OnceLock<Sender<Job>> = OnceLock::new();

/// Opens the overview, or closes it when it is open
pub fn toggle(wm: &mut WindowManager) {
    let snapshot = snapshot(wm);
    let sender = OVERVIEW.get_or_init(|| {
        let (sender, receiver) = crossbeam_channel::unbounded();
        std::thread::spawn(move || run(receiver));
        sender
    });
    let _ = sender.send(Job::Toggle(snapshot));
}

fn snapshot(wm: &mut WindowManager) -> Vec<MonitorView> {
    let mut monitors = vec![];
    let numbered = crate::hypr::numbered_workspaces();
    let focused_monitor = wm.monitors.focused_idx();
    for (m_idx, monitor) in wm.monitors.elements_mut().iter_mut().enumerate() {
        let work_area = monitor.work_area_size;
        let focused_workspace = monitor.focused_workspace_idx();
        let monitor_id = monitor.id;
        let blocked = monitor.desktop_reveal.is_active()
            || crate::hypr::special::overlays_monitor(m_idx, monitor_id)
            || crate::animation::workspace::is_switching_workspace(monitor_id);
        let mut workspaces = vec![];
        let visible_slots: Vec<_> = (0..monitor.workspaces().len())
            .filter(|&slot| !numbered || monitor.shows_numbered_workspace(m_idx, slot))
            .collect();
        let focused_card = visible_slots.iter().position(|&slot| slot == focused_workspace).unwrap_or_default();

        for idx in visible_slots {
            let workspace = &mut monitor.workspaces_mut()[idx];
            let shown = idx == focused_workspace;
            let drop_allowed = !blocked && accepts_drop(workspace);
            let selection = if !blocked && (numbered || drop_allowed) {
                let identity = if numbered { &mut workspace.numbered_overview_identity } else { &mut workspace.drag_route_identity };
                identity
                    .capture()
                    .map(|identity| WorkspaceRoute {
                        monitor: monitor_id,
                        identity,
                    })
            } else {
                None
            };
            let route = selection.filter(|_| drop_allowed);
            let mut windows = vec![];

            let tiles = workspace.containers().len();
            let layout_is_current = workspace.latest_layout.len() == tiles;
            for (c_idx, container) in workspace.containers.elements().iter().enumerate() {
                let Some(window) = container.focused_window() else {
                    continue;
                };
                // the shown workspace: where the window really is; a hidden one: its tile
                let rect = if shown {
                    frame(window.hwnd).unwrap_or_default()
                } else if layout_is_current {
                    workspace
                        .latest_layout
                        .get(c_idx)
                        .copied()
                        .unwrap_or_default()
                } else {
                    // A hidden workspace can change membership without being laid out. Give
                    // its actual windows pickable thumbnails, without changing resize history.
                    fallback_tile(work_area, c_idx, tiles)
                };
                let move_owner =
                    (route.is_some() && !container.locked && container.windows().len() == 1)
                        .then(|| WindowsApi::window_thread_process_id(window.hwnd))
                        .filter(|owner| owner.0 != 0 && owner.1 != 0);
                windows.push(WindowView {
                    hwnd: window.hwnd,
                    rect,
                    move_owner,
                });
            }

            if let Some(monocle) = &workspace.monocle_container
                && let Some(window) = monocle.focused_window()
            {
                windows.push(WindowView {
                    hwnd: window.hwnd,
                    rect: work_area,
                    move_owner: None,
                });
            }

            for window in workspace.floating_windows.elements() {
                let rect = if shown {
                    frame(window.hwnd).unwrap_or_default()
                } else {
                    parked_rect(window.hwnd).unwrap_or_default()
                };
                windows.push(WindowView {
                    hwnd: window.hwnd,
                    rect,
                    move_owner: None,
                });
            }

            let focused = workspace
                .focused_container()
                .and_then(|c| c.focused_window())
                .map(|w| w.hwnd);
            windows.retain(|w| w.rect.right > 0 && w.rect.bottom > 0);
            workspaces.push(WorkspaceView {
                windows,
                focused,
                route,
                numbered_selection: selection.filter(|_| numbered),
            });
        }

        monitors.push(MonitorView {
            focused: m_idx == focused_monitor,
            size: monitor.size,
            work_area,
            focused_workspace: focused_card,
            workspaces,
            numbered,
        });
    }
    monitors
}

fn fallback_tile(area: Rect, index: usize, count: usize) -> Rect {
    let columns = count.isqrt() + usize::from(count.isqrt().pow(2) != count);
    let rows = count.div_ceil(columns);
    let (column, row) = (index % columns, index / columns);
    let width = area.right / columns as i32;
    let height = area.bottom / rows as i32;
    Rect {
        left: area.left + column as i32 * width,
        top: area.top + row as i32 * height,
        right: width.saturating_sub(8),
        bottom: height.saturating_sub(8),
    }
}

/// frame (no invisible resize borders) of a window as komorebi's Rect (left, top, width, height)
fn frame(hwnd: isize) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            HWND(hwnd as _),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    Some(Rect {
        left: r.left,
        top: r.top,
        right: r.right - r.left,
        bottom: r.bottom - r.top,
    })
}

/// where a parked floating window will be when its workspace is shown again
fn parked_rect(hwnd: isize) -> Option<Rect> {
    let (x, y) = crate::park::original(hwnd)?;
    let f = frame(hwnd)?;
    Some(Rect {
        left: x,
        top: y,
        right: f.right,
        bottom: f.bottom,
    })
}

fn raw_rect(hwnd: isize) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as _), &mut r) }.ok()?;
    Some(r)
}

fn send(message: &SocketMessage) {
    if let Ok(bytes) = message.as_bytes()
        && let Ok(mut stream) = UnixStream::connect(DATA_DIR.join("komorebi.sock"))
    {
        let _ = stream.write_all(&bytes);
    }
}

fn point_of(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    }
}

extern "system" fn callback(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_LBUTTONDOWN => {
            let point = point_of(lparam);
            unsafe {
                let _ = SetCapture(hwnd);
                if GetCapture() != hwnd {
                    return LRESULT(0);
                }
            }
            let overlay = hwnd.0 as isize;
            *CAPTURED.lock() = Some((overlay, point, false));
            INPUT.lock().push(Input::Press(overlay, point));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let point = point_of(lparam);
            if let Some((overlay, start, crossed)) = &mut *CAPTURED.lock()
                && *overlay == hwnd.0 as isize
            {
                let first_crossing =
                    !*crossed && gesture::crossed_threshold((start.x, start.y), (point.x, point.y));
                *crossed |= first_crossing;
                let mut input = INPUT.lock();
                if !first_crossing
                    && let Some(Input::Motion(previous, pending, false)) = input.last_mut()
                    && *previous == *overlay
                {
                    *pending = point;
                } else {
                    input.push(Input::Motion(*overlay, point, first_crossing));
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let point = point_of(lparam);
            if retire_capture(hwnd) {
                INPUT.lock().push(Input::Release(hwnd.0 as isize, point));
                // Retire ownership before ReleaseCapture sends WM_CAPTURECHANGED.
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            if retire_capture(hwnd) {
                INPUT.lock().push(Input::LostCapture);
                if message == WM_CANCELMODE {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            // the wheel message carries screen coordinates
            let mut point = point_of(lparam);
            unsafe {
                let _ = ScreenToClient(hwnd, &mut point);
            }
            INPUT
                .lock()
                .push(Input::Wheel(hwnd.0 as isize, delta, point));
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            INPUT.lock().push(Input::Cancel);
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            INPUT.lock().push(Input::Cancel);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let key = wparam.0 as u16;
            let overlay = hwnd.0 as isize;
            if key == VK_LEFT.0 || key == 0x48 || key == 0x41 {
                INPUT.lock().push(Input::Step(overlay, -1));
            } else if key == VK_RIGHT.0 || key == 0x4C || key == 0x44 {
                INPUT.lock().push(Input::Step(overlay, 1));
            } else if key == VK_RETURN.0 || key == VK_SPACE.0 {
                INPUT.lock().push(Input::Choose(overlay));
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let hdc = BeginPaint(hwnd, &mut ps);
                let background = CreateSolidBrush(COLORREF(BACKGROUND));
                FillRect(hdc, &ps.rcPaint, background);
                let _ = DeleteObject(background.into());
                if let Some((tiles, highlighted)) = PAINT.lock().get(&(hwnd.0 as isize))
                    && let Some(tile) = tiles.get(*highlighted)
                {
                    let brush = CreateSolidBrush(COLORREF(HIGHLIGHT));
                    for grow in 2..5 {
                        let r = RECT {
                            left: tile.left - grow,
                            top: tile.top - grow,
                            right: tile.right + grow,
                            bottom: tile.bottom + grow,
                        };
                        FrameRect(hdc, &r, brush);
                    }
                    let _ = DeleteObject(brush.into());
                }
                if let Some((overlay, target)) = *DROP_TARGET.lock()
                    && overlay == hwnd.0 as isize
                    && let Some(tile) = PAINT
                        .lock()
                        .get(&overlay)
                        .and_then(|(tiles, _)| tiles.get(target))
                        .copied()
                {
                    let brush = CreateSolidBrush(COLORREF(0x0079_C7E7));
                    for grow in 2..5 {
                        FrameRect(
                            hdc,
                            &RECT {
                                left: tile.left - grow,
                                top: tile.top - grow,
                                right: tile.right + grow,
                                bottom: tile.bottom + grow,
                            },
                            brush,
                        );
                    }
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn create_overlay(size: Rect) -> Option<isize> {
    let class_name = w!("komorebi-aether-overview");
    let h_module = crate::windows_api::WindowsApi::module_handle_w().ok()?;
    let class = WNDCLASSW {
        hInstance: h_module.into(),
        lpszClassName: class_name,
        lpfnWndProc: Some(callback),
        ..Default::default()
    };
    let _ = crate::windows_api::WindowsApi::register_class_w(&class);

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name,
            class_name,
            WS_POPUP,
            size.left,
            size.top,
            size.right,
            size.bottom,
            None,
            None,
            Some(h_module.into()),
            None,
        )
    }
    .ok()?;
    Some(hwnd.0 as isize)
}

fn pump() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn update(id: isize, destination: RECT, source: RECT) {
    update_with_opacity(id, destination, source, 255);
}

fn update_with_opacity(id: isize, destination: RECT, source: RECT, opacity: u8) {
    let properties = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_RECTSOURCE
            | DWM_TNP_OPACITY
            | DWM_TNP_VISIBLE
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: destination,
        rcSource: source,
        opacity,
        fVisible: true.into(),
        fSourceClientAreaOnly: false.into(),
    };
    let _ = unsafe { DwmUpdateThumbnailProperties(id, &properties) };
}

struct Thumb {
    id: isize,
    /// rect inside its workspace tile, relative to the work area, at full size
    rect: Rect,
    /// the visible frame inside the window (crops the invisible resize borders)
    source: RECT,
    workspace: usize,
    hwnd: Option<isize>,
}

struct Ghost {
    overlay: isize,
    id: isize,
}

impl Drop for Ghost {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.id) };
    }
}

struct Press {
    screen: usize,
    gesture: Gesture<DragSource>,
    preview: Option<(RECT, RECT)>,
    ghost: Option<Ghost>,
}

impl Press {
    fn new(screen: usize, view: &Screen, point: POINT) -> Self {
        let movable = view.hit(point).and_then(|(ws, hwnd)| {
            let hwnd = hwnd?;
            let workspace = &view.view.workspaces[ws];
            let owner = workspace
                .windows
                .iter()
                .find(|w| w.hwnd == hwnd)?
                .move_owner?;
            let thumb = view
                .thumbs
                .iter()
                .find(|t| t.hwnd == Some(hwnd) && t.workspace == ws)?;
            let tile = view.tiles[ws];
            let (x, y) = view.camera(
                tile.left as f64 + thumb.rect.left as f64 * view.scale,
                tile.top as f64 + thumb.rect.top as f64 * view.scale,
                1.0,
            );
            let scale = view.scale * view.zoom;
            let left = x.round() as i32 - point.x;
            let top = y.round() as i32 - point.y;
            let rect = RECT {
                left,
                top,
                right: left + (thumb.rect.right as f64 * scale).round().max(1.0) as i32,
                bottom: top + (thumb.rect.bottom as f64 * scale).round().max(1.0) as i32,
            };
            Some((
                DragSource {
                    hwnd,
                    owner,
                    route: workspace.route?,
                },
                (thumb.source, rect),
            ))
        });
        Self {
            screen,
            gesture: Gesture::new((point.x, point.y), movable.map(|(source, _)| source)),
            preview: movable.map(|(_, preview)| preview),
            ghost: None,
        }
    }

    fn show_preview(&mut self, source: DragSource, screen: &Screen, point: POINT) {
        let Some((crop, mut rect)) = self.preview else {
            return;
        };
        if self
            .ghost
            .as_ref()
            .is_some_and(|ghost| ghost.overlay != screen.overlay)
        {
            self.ghost = None;
        }
        if self.ghost.is_none()
            && let Ok(id) =
                unsafe { DwmRegisterThumbnail(HWND(screen.overlay as _), HWND(source.hwnd as _)) }
        {
            self.ghost = Some(Ghost {
                overlay: screen.overlay,
                id,
            });
        }
        if let Some(ghost) = &self.ghost {
            rect.left += point.x;
            rect.right += point.x;
            rect.top += point.y;
            rect.bottom += point.y;
            update_with_opacity(ghost.id, rect, crop, 216);
        }
    }
}

fn screen_under(screens: &[Screen], from: usize, point: POINT) -> Option<(usize, POINT)> {
    let origin = screens[from].view.size;
    let (x, y) = (origin.left + point.x, origin.top + point.y);
    screens.iter().enumerate().find_map(|(index, screen)| {
        let size = screen.view.size;
        let local = POINT {
            x: x - size.left,
            y: y - size.top,
        };
        (local.x >= 0 && local.x < size.right && local.y >= 0 && local.y < size.bottom)
            .then_some((index, local))
    })
}

fn highlight_target(next: Option<(isize, usize)>) {
    let previous = {
        let mut target = DROP_TARGET.lock();
        if *target == next {
            return;
        }
        std::mem::replace(&mut *target, next)
    };
    let new_screen = next.filter(|v| Some(v.0) != previous.map(|p| p.0));
    for (overlay, _) in previous.into_iter().chain(new_screen) {
        let _ = unsafe { InvalidateRect(Some(HWND(overlay as _)), None, false) };
    }
}

fn retire_capture(hwnd: HWND) -> bool {
    let mut captured = CAPTURED.lock();
    if captured.is_some_and(|(overlay, ..)| overlay == hwnd.0 as isize) {
        *captured = None;
        true
    } else {
        false
    }
}

fn clear_capture() {
    let captured = CAPTURED.lock().take();
    if captured.is_some() {
        let _ = unsafe { ReleaseCapture() };
    }
}

struct Screen {
    overlay: isize,
    view: MonitorView,
    /// tile rects in overlay coordinates, one per workspace
    tiles: Vec<RECT>,
    scale: f64,
    thumbs: Vec<Thumb>,
    /// which tile the zoom starts from / ends in
    zoom_into: usize,
    /// the free camera over the zoomed-out canvas (mouse wheel zooms around the cursor, dragging pans):
    /// a point p of the canvas is drawn at (p - centre) * zoom + centre + pan
    zoom: f64,
    pan: (f64, f64),
}

impl Screen {
    fn new(view: MonitorView) -> Option<Self> {
        let overlay = create_overlay(view.size)?;
        let n = view.workspaces.len().max(1) as i32;
        let (w, h) = (view.size.right, view.size.bottom);
        let wa = view.work_area;
        let tile_w = (w - GAP * (n + 1)) / n;
        let scale = tile_w as f64 / wa.right.max(1) as f64;
        let tile_h = (wa.bottom as f64 * scale) as i32;
        let top = (h - tile_h) / 2;
        let tiles = (0..n)
            .map(|i| RECT {
                left: GAP + i * (tile_w + GAP),
                top,
                right: GAP + i * (tile_w + GAP) + tile_w,
                bottom: top + tile_h,
            })
            .collect::<Vec<_>>();

        let mut thumbs = vec![];
        // the wallpaper behind everything, over the whole monitor (like niri): dims a little when zoomed out
        if let Some(wallpaper) = crate::animation::workspace::wallpaper_for(view.size)
            && let Ok(id) =
                unsafe { DwmRegisterThumbnail(HWND(overlay as _), HWND(wallpaper as _)) }
            && let Some(raw) = raw_rect(wallpaper)
        {
            thumbs.push(Thumb {
                id,
                rect: Rect {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                },
                source: RECT {
                    left: view.size.left - raw.left,
                    top: view.size.top - raw.top,
                    right: view.size.left - raw.left + w,
                    bottom: view.size.top - raw.top + h,
                },
                workspace: BACKDROP,
                hwnd: None,
            });
        }
        for (ws_idx, workspace) in view.workspaces.iter().enumerate() {
            // the wallpaper behind each workspace
            if let Some(wallpaper) = crate::animation::workspace::wallpaper_for(wa)
                && let Ok(id) =
                    unsafe { DwmRegisterThumbnail(HWND(overlay as _), HWND(wallpaper as _)) }
                && let Some(raw) = raw_rect(wallpaper)
            {
                thumbs.push(Thumb {
                    id,
                    rect: Rect {
                        left: 0,
                        top: 0,
                        right: wa.right,
                        bottom: wa.bottom,
                    },
                    source: RECT {
                        left: wa.left - raw.left,
                        top: wa.top - raw.top,
                        right: wa.left - raw.left + wa.right,
                        bottom: wa.top - raw.top + wa.bottom,
                    },
                    workspace: ws_idx,
                    hwnd: None,
                });
            }

            for window in &workspace.windows {
                let Ok(id) =
                    (unsafe { DwmRegisterThumbnail(HWND(overlay as _), HWND(window.hwnd as _)) })
                else {
                    continue;
                };
                let raw = raw_rect(window.hwnd).unwrap_or_default();
                let f = frame(window.hwnd).unwrap_or(Rect {
                    left: raw.left,
                    top: raw.top,
                    right: raw.right - raw.left,
                    bottom: raw.bottom - raw.top,
                });
                thumbs.push(Thumb {
                    id,
                    rect: Rect {
                        left: window.rect.left - wa.left,
                        top: window.rect.top - wa.top,
                        right: window.rect.right,
                        bottom: window.rect.bottom,
                    },
                    source: RECT {
                        left: f.left - raw.left,
                        top: f.top - raw.top,
                        right: f.left - raw.left + f.right,
                        bottom: f.top - raw.top + f.bottom,
                    },
                    workspace: ws_idx,
                    hwnd: Some(window.hwnd),
                });
            }
        }

        let zoom_into = view.focused_workspace;
        Some(Self {
            overlay,
            view,
            tiles,
            scale,
            thumbs,
            zoom_into,
            zoom: 1.0,
            pan: (0.0, 0.0),
        })
    }

    fn centre(&self) -> (f64, f64) {
        (
            self.view.size.right as f64 / 2.0,
            self.view.size.bottom as f64 / 2.0,
        )
    }

    /// canvas -> screen with the camera applied by `e` (so the zoom in/out animations still start and end
    /// on the real screen)
    fn camera(&self, x: f64, y: f64, e: f64) -> (f64, f64) {
        let (cx, cy) = self.centre();
        let z = 1.0 + (self.zoom - 1.0) * e;
        (
            (x - cx) * z + cx + self.pan.0 * e,
            (y - cy) * z + cy + self.pan.1 * e,
        )
    }

    /// screen -> canvas (fully zoomed out)
    fn uncamera(&self, point: POINT) -> POINT {
        let (cx, cy) = self.centre();
        POINT {
            x: ((point.x as f64 - cx - self.pan.0) / self.zoom + cx).round() as i32,
            y: ((point.y as f64 - cy - self.pan.1) / self.zoom + cy).round() as i32,
        }
    }

    /// the wheel: zoom around the cursor, keeping what is under it under it
    fn wheel(&mut self, delta: i32, cursor: POINT) {
        let world = self.uncamera(cursor);
        let zoom = (self.zoom * 1.15f64.powf(delta as f64 / 120.0)).clamp(0.35, 8.0);
        let (cx, cy) = self.centre();
        self.zoom = zoom;
        self.pan = (
            cursor.x as f64 - cx - (world.x as f64 - cx) * zoom,
            cursor.y as f64 - cy - (world.y as f64 - cy) * zoom,
        );
        self.place(1.0);
    }

    fn drag(&mut self, dx: i32, dy: i32) {
        self.pan.0 += dx as f64;
        self.pan.1 += dy as f64;
        self.place(1.0);
    }

    /// At 0 the selected tile fills the work area; at 1 the overview is settled.
    fn place(&self, progress: f64) {
        let Some(home) = self.tiles.get(self.zoom_into).copied() else {
            return;
        };
        let (e, spatial_scale) = bounded_pose(progress);
        let (cx, cy) = self.centre();
        let wa = self.view.work_area;
        let origin_x = (wa.left - self.view.size.left) as f64;
        let origin_y = (wa.top - self.view.size.top) as f64;
        let inv = 1.0 / self.scale;
        // a point of the zoomed-out picture -> where it is at progress e
        let map = |x: f64, y: f64| {
            let sx = origin_x + (x - home.left as f64) * inv;
            let sy = origin_y + (y - home.top as f64) * inv;
            (sx + (x - sx) * e, sy + (y - sy) * e)
        };
        let to_rect = |l: f64, t: f64, r: f64, b: f64| {
            let (l, t) = map(l, t);
            let (r, b) = map(r, b);
            let (l, t) = self.camera(l, t, e);
            let (r, b) = self.camera(r, b, e);
            RECT {
                left: (cx + (l - cx) * spatial_scale).round() as i32,
                top: (cy + (t - cy) * spatial_scale).round() as i32,
                right: (cx + (r - cx) * spatial_scale).round() as i32,
                bottom: (cy + (b - cy) * spatial_scale).round() as i32,
            }
        };

        let tiles: Vec<RECT> = self
            .tiles
            .iter()
            .map(|t| to_rect(t.left as f64, t.top as f64, t.right as f64, t.bottom as f64))
            .collect();

        for thumb in &self.thumbs {
            if thumb.workspace == BACKDROP {
                let full = RECT {
                    left: 0,
                    top: 0,
                    right: thumb.rect.right,
                    bottom: thumb.rect.bottom,
                };
                update_with_opacity(
                    thumb.id,
                    full,
                    thumb.source,
                    (255.0 - BACKDROP_DIM * e).round() as u8,
                );
                continue;
            }
            let Some(tile) = self.tiles.get(thumb.workspace) else {
                continue;
            };
            let l = tile.left as f64 + thumb.rect.left as f64 * self.scale;
            let t = tile.top as f64 + thumb.rect.top as f64 * self.scale;
            let r = l + thumb.rect.right as f64 * self.scale;
            let b = t + thumb.rect.bottom as f64 * self.scale;
            update(thumb.id, to_rect(l, t, r, b), thumb.source);
        }

        PAINT.lock().insert(self.overlay, (tiles, self.zoom_into));
        unsafe {
            let _ = InvalidateRect(Some(HWND(self.overlay as _)), None, false);
        }
    }

    fn tile_at_canvas(&self, point: POINT) -> Option<usize> {
        self.tiles.iter().position(|t| {
            point.x >= t.left && point.x < t.right && point.y >= t.top && point.y < t.bottom
        })
    }

    fn drop_target(&self, point: POINT, source: DragSource) -> Option<(usize, WorkspaceRoute)> {
        // Use the exact rounded rectangles last published by place(), not a
        // rounded inverse camera transform. They differ at high zoom.
        let index = PAINT.lock().get(&self.overlay)?.0.iter().position(|rect| {
            point.x >= rect.left
                && point.x < rect.right
                && point.y >= rect.top
                && point.y < rect.bottom
        })?;
        if index == self.view.focused_workspace {
            return None;
        }
        let route = self.view.workspaces.get(index)?.route;
        gesture::different_target(source.route, route).map(|route| (index, route))
    }

    /// (workspace, window) under a point of the overlay, when zoomed out
    fn hit(&self, point: POINT) -> Option<(usize, Option<isize>)> {
        let point = self.uncamera(point);
        let ws = self.tile_at_canvas(point)?;
        let tile = self.tiles[ws];
        // topmost window first
        let window = self.thumbs.iter().rev().find_map(|thumb| {
            let hwnd = thumb.hwnd?;
            if thumb.workspace != ws {
                return None;
            }
            let l = tile.left + (thumb.rect.left as f64 * self.scale) as i32;
            let t = tile.top + (thumb.rect.top as f64 * self.scale) as i32;
            let r = l + (thumb.rect.right as f64 * self.scale) as i32;
            let b = t + (thumb.rect.bottom as f64 * self.scale) as i32;
            (point.x >= l && point.x < r && point.y >= t && point.y < b).then_some(hwnd)
        });
        Some((ws, window))
    }

    fn destroy(self) {
        for thumb in &self.thumbs {
            let _ = unsafe { DwmUnregisterThumbnail(thumb.id) };
        }
        PAINT.lock().remove(&self.overlay);
        unsafe {
            let _ = DestroyWindow(HWND(self.overlay as _));
        }
    }
}

fn system_animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    WindowsApi::system_parameters_info_w(
        SPI_GETCLIENTAREAANIMATION,
        0,
        std::ptr::from_mut(&mut enabled).cast(),
        Default::default(),
    )
    .is_err()
        || enabled.as_bool()
}

fn animate(screens: &[Screen], zoom_out: bool) {
    let motion = overview_motion();
    if motion.duration.is_zero() || !system_animations_enabled() {
        for screen in screens {
            screen.place(if zoom_out { 1.0 } else { 0.0 });
        }
        pump();
        return;
    }
    let start = Instant::now();
    loop {
        let p = start.elapsed().as_secs_f64() / motion.duration.as_secs_f64();
        let e = motion.progress(p);
        let e = if zoom_out { e } else { 1.0 - e };
        for screen in screens {
            screen.place(e);
        }
        pump();
        let _ = unsafe { DwmFlush() };
        if p >= 1.0 {
            break;
        }
    }
}

fn hand_off_foreground(screens: &[Screen], previous: Option<isize>, grabbed: isize) -> bool {
    let is_overlay = |hwnd| screens.iter().any(|screen| screen.overlay == hwnd);
    let safe = |hwnd| hwnd != grabbed && !is_overlay(hwnd);
    let foreground = || WindowsApi::foreground_window().ok();
    let Some(current) = foreground() else {
        return false;
    };
    if !is_overlay(current) {
        return safe(current);
    }

    // Transfer before closing instead of asking Windows to choose a fallback.
    // A peer can still disappear; the drop consumer fences that later race.
    let peers = screens
        .iter()
        .find(|screen| screen.view.focused)
        .into_iter()
        .filter_map(|screen| screen.view.workspaces.get(screen.view.focused_workspace))
        .flat_map(|workspace| {
            workspace
                .focused
                .into_iter()
                .chain(workspace.windows.iter().map(|w| w.hwnd))
        });
    let shell = unsafe { GetShellWindow() }.0 as isize;
    for hwnd in previous
        .into_iter()
        .chain(peers)
        .filter(|&hwnd| safe(hwnd) && crate::Window { hwnd }.visible_workspace_owner().is_some())
        .chain((shell != 0 && safe(shell)).then_some(shell))
    {
        if let Some(current) = foreground().filter(|current| !is_overlay(*current)) {
            return safe(current);
        }
        let _ = unsafe { SetForegroundWindow(HWND(hwnd as _)) };
        if foreground().is_some_and(safe) {
            return true;
        }
    }
    false
}

fn run(receiver: Receiver<Job>) {
    while let Ok(job) = receiver.recv() {
        let Job::Toggle(views) = job;
        let previous = WindowsApi::foreground_window().ok();
        let mut screens: Vec<Screen> = views.into_iter().filter_map(Screen::new).collect();
        if screens.is_empty() {
            continue;
        }

        // show at e = 0 (identical to the screen), then zoom out
        for screen in &screens {
            screen.place(0.0);
            unsafe {
                let _ = SetWindowPos(
                    HWND(screen.overlay as _),
                    Some(HWND_TOPMOST),
                    screen.view.size.left,
                    screen.view.size.top,
                    screen.view.size.right,
                    screen.view.size.bottom,
                    SWP_SHOWWINDOW,
                );
            }
        }
        let keys = screens
            .iter()
            .find(|s| s.view.focused)
            .map_or(screens[0].overlay, |s| s.overlay);
        unsafe {
            let _ = SetForegroundWindow(HWND(keys as _));
        }
        animate(&screens, true);
        clear_capture();
        INPUT.lock().clear();

        // wait for a choice
        let mut chosen: Option<(usize, usize, Option<isize>)> = None;
        let mut press: Option<Press> = None;
        let mut intent = None;
        'wait: loop {
            pump();
            if receiver.try_recv().is_ok() {
                break 'wait; // the overview key again: back where we were
            }
            let inputs = std::mem::take(&mut *INPUT.lock());
            for input in inputs {
                match input {
                    Input::Cancel => break 'wait,
                    Input::LostCapture => {
                        press = None;
                        highlight_target(None);
                    }
                    Input::Press(overlay, point) => {
                        if let Some(index) = screens.iter().position(|s| s.overlay == overlay) {
                            press = Some(Press::new(index, &screens[index], point));
                            highlight_target(None);
                        }
                    }
                    Input::Motion(overlay, point, _) => {
                        let Some(active) = &mut press else { continue };
                        if screens[active.screen].overlay != overlay {
                            continue;
                        }
                        match active.gesture.motion((point.x, point.y)) {
                            Action::Pan((dx, dy)) => screens[active.screen].drag(dx, dy),
                            Action::Preview(source) => {
                                let hovered = screen_under(&screens, active.screen, point);
                                if let Some((index, local)) = hovered {
                                    active.show_preview(source, &screens[index], local);
                                } else {
                                    active.ghost = None;
                                }
                                highlight_target(hovered.and_then(|(index, local)| {
                                    let screen = &screens[index];
                                    screen
                                        .drop_target(local, source)
                                        .map(|(tile, _)| (screen.overlay, tile))
                                }));
                            }
                            _ => {}
                        }
                    }
                    Input::Release(overlay, point) => {
                        let Some(active) = press.take() else { continue };
                        highlight_target(None);
                        if screens[active.screen].overlay != overlay {
                            continue;
                        }
                        match active.gesture.release((point.x, point.y)) {
                            Action::Click => {
                                chosen = screens[active.screen]
                                    .hit(point)
                                    .map(|(ws, window)| (active.screen, ws, window));
                                break 'wait;
                            }
                            Action::Drop(source) => {
                                intent = screen_under(&screens, active.screen, point)
                                    .and_then(|(index, local)| {
                                        screens[index].drop_target(local, source)
                                    })
                                    .map(|(_, target)| OverviewDrop { source, target });
                                if intent.is_some()
                                    && hand_off_foreground(&screens, previous, source.hwnd)
                                {
                                    break 'wait;
                                }
                                intent = None;
                            }
                            _ => {}
                        }
                    }
                    Input::Wheel(..) | Input::Step(..) | Input::Choose(..) if press.is_some() => {}
                    Input::Wheel(overlay, delta, point) => {
                        if let Some(screen) = screens.iter_mut().find(|s| s.overlay == overlay) {
                            screen.wheel(delta, point);
                        }
                    }

                    Input::Step(overlay, step) => {
                        if let Some(screen) = screens.iter_mut().find(|s| s.overlay == overlay) {
                            let last = screen.tiles.len().saturating_sub(1) as i32;
                            screen.zoom_into =
                                (screen.zoom_into as i32 + step).clamp(0, last) as usize;
                            screen.place(1.0);
                        }
                    }
                    Input::Choose(overlay) => {
                        if let Some(m) = screens.iter().position(|s| s.overlay == overlay) {
                            chosen = Some((m, screens[m].zoom_into, None));
                            break 'wait;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }

        clear_capture();
        highlight_target(None);
        drop(press);
        // A move keeps the current workspace and does not animate stale thumbnails.
        if let Some(intent) = intent {
            for screen in screens.drain(..) {
                screen.destroy();
            }
            let _ =
                crate::winevent_listener::event_tx().send(WindowManagerEvent::OverviewDrop(intent));
            continue;
        }

        // switch underneath the overlay, then zoom into the chosen workspace
        if let Some((m, card, window)) = chosen {
            if screens[m].view.numbered {
                if screens[m].view.workspaces[card].numbered_selection.is_some_and(|route| select_numbered_workspace(route, window)) {
                    screens[m].zoom_into = card;
                }
                chosen = None; // the validated route already handled foreground
            } else if !crate::hypr::numbered_workspaces() {
                send(&SocketMessage::FocusMonitorWorkspaceNumber(m, card));
                screens[m].zoom_into = card;
            } else {
                chosen = None;
            }
        }
        animate(&screens, false);
        if let Some((_, _, Some(hwnd))) = chosen {
            unsafe {
                let _ = SetForegroundWindow(HWND(hwnd as _));
            }
        }
        for screen in screens.drain(..) {
            screen.destroy();
        }
        // toggles which came in while it was closing
        while receiver.try_recv().is_ok() {}
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;
    use crate::{Window, container::Container, monitor::Monitor};

    struct FixtureWindow(isize);

    impl Drop for FixtureWindow {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(HWND(self.0 as _)) };
        }
    }

    #[test]
    fn fallback_during_drop_does_not_follow_but_later_activation_does() -> color_eyre::Result<()> {
        use crate::windows_api::FIXTURE_FOREGROUND;
        use crate::winevent::WinEvent;
        use color_eyre::eyre::OptionExt;

        // The live consumer persists HWND and park journals. Use a child so
        // neither the journals nor managed-presentation state leak to siblings.
        const CHILD: &str = "AETHERWM_OVERVIEW_FOREGROUND_FIXTURE_CHILD";
        const FILTER: &str =
            "overview::drop_tests::fallback_during_drop_does_not_follow_but_later_activation_does";
        if std::env::var(CHILD).as_deref() != Ok(FILTER) {
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", FILTER, "--test-threads=1", "--format=pretty"])
                .env(CHILD, FILTER)
                .output()?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let passed = format!("test {FILTER} ... ok");
            assert!(
                output.status.success() && stdout.lines().any(|line| line == passed),
                "isolated overview fixture exited {}:\n{stdout}\n{stderr}",
                output.status,
            );
            return Ok(());
        }

        let bounds = Rect {
            left: 0,
            top: 0,
            right: 800,
            bottom: 600,
        };
        let grabbed = FixtureWindow(create_overlay(bounds).ok_or_eyre("create grabbed fixture")?);
        let peer = FixtureWindow(create_overlay(bounds).ok_or_eyre("create handoff fixture")?);
        let window = Window { hwnd: grabbed.0 };
        let owner = WindowsApi::window_thread_process_id(window.hwnd);
        let (_sender, receiver) = crossbeam_channel::unbounded();
        let mut wm = WindowManager::new(receiver, Some(DATA_DIR.join("overview-focus.sock")))?;
        wm.virtual_desktop_id = None;
        wm.mouse_follows_focus = false;
        let mut monitor = Monitor::placeholder();
        monitor.id = 17;
        monitor.size = bounds;
        monitor.work_area_size = bounds;
        monitor.workspaces_mut().resize_with(2, Workspace::default);
        let mut container = Container::default();
        container.add_window(window);
        monitor.workspaces_mut()[0].add_container_to_back(container);
        let route = |workspace: &mut Workspace| WorkspaceRoute {
            monitor: 17,
            identity: workspace.drag_route_identity.capture().unwrap(),
        };
        let source = DragSource {
            hwnd: window.hwnd,
            owner,
            route: route(&mut monitor.workspaces_mut()[0]),
        };
        let target = route(&mut monitor.workspaces_mut()[1]);
        wm.monitors_mut().push_back(monitor);
        wm.desktop_presentation_owners = Some([(window.hwnd, owner)].into());
        crate::desktop_reveal::use_managed_presentation();

        // Keep the real park behind a held placement turn. The fallback tick
        // below will be strictly after route_changed but before park returns.
        let (release, held) = crossbeam_channel::bounded::<()>(0);
        crate::placement_lane::reserve(window.hwnd, false, move || {
            let _ = held.recv();
        })();
        FIXTURE_FOREGROUND.set(Some(peer.0));
        wm.process_event(WindowManagerEvent::OverviewDrop(OverviewDrop { source, target }))?;
        assert!(wm.monitors()[0].workspaces()[1].contains_managed_window(window.hwnd));
        assert_eq!(wm.monitors()[0].focused_workspace_idx(), 0);

        let deadline = Instant::now() + Duration::from_secs(2);
        let next_tick = || {
            let before = unsafe { GetTickCount64() };
            loop {
                let now = unsafe { GetTickCount64() };
                if now > before {
                    break now;
                }
                assert!(Instant::now() < deadline, "uptime clock did not advance");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let fallback_tick = next_tick();
        let replay = |wm: &mut WindowManager, event_tick: u64| -> color_eyre::Result<()> {
            FIXTURE_FOREGROUND.set(Some(window.hwnd));
            let event = crate::windows_callbacks::observe_top_level(
                WindowManagerEvent::FocusChange(WinEvent::SystemForeground, window),
                0,
                event_tick as u32,
                || unsafe { GetTickCount64() },
            );
            assert!(matches!(event, WindowManagerEvent::TopLevelObservation(_, _, _, id) if id != 0));
            wm.process_event(event)
        };
        replay(&mut wm, fallback_tick)?;
        assert_eq!(
            wm.monitors()[0].focused_workspace_idx(), 0,
            "fallback followed before park settled",
        );

        let settled = crate::placement_lane::completion(window.hwnd);
        drop(release);
        // Service-session windows are real but owned by this fixture thread.
        // Pump cross-thread messages to let the deferred park return.
        loop {
            pump();
            if settled.try_recv().is_ok() {
                break;
            }
            assert!(Instant::now() < deadline, "native fixture placement did not settle");
            std::thread::sleep(Duration::from_millis(1));
        }
        if !crate::com::cloak_available() {
            assert!(crate::park::is_physically_parked(window.hwnd));
        }

        // Deliver the same generation time under a new receipt after park.
        // A delivery clock, or a fence closed at model commit, would follow it.
        replay(&mut wm, fallback_tick)?;
        assert_eq!(
            wm.monitors()[0].focused_workspace_idx(), 0,
            "fallback followed the dropped tile",
        );
        replay(&mut wm, next_tick())?;
        assert_eq!(
            wm.monitors()[0].focused_workspace_idx(), 1,
            "later activation did not follow",
        );
        FIXTURE_FOREGROUND.set(None);
        Ok(())
    }

    #[test]
    fn consumer_moves_only_the_grabbed_window_and_rejects_replaced_routes() -> color_eyre::Result<()>
    {
        use color_eyre::eyre::OptionExt;

        let bounds = Rect {
            left: 0,
            top: 0,
            right: 160,
            bottom: 100,
        };
        let grabbed =
            FixtureWindow(create_overlay(bounds).ok_or_eyre("create grabbed fixture window")?);
        let peer = FixtureWindow(create_overlay(bounds).ok_or_eyre("create peer fixture window")?);
        let (_sender, receiver) = crossbeam_channel::unbounded();
        let mut wm = WindowManager::new(receiver, Some(DATA_DIR.join("overview.sock")))?;
        wm.virtual_desktop_id = None;

        let mut monitor = Monitor::placeholder();
        monitor.id = 17;
        // Both tiles are on a background workspace: no show, activation or position write.
        monitor.workspaces_mut().resize_with(3, Workspace::default);
        for hwnd in [grabbed.0, peer.0] {
            let mut container = Container::default();
            container.add_window(Window { hwnd });
            monitor.workspaces_mut()[1].add_container_to_back(container);
        }
        let route = |workspace: &mut Workspace| WorkspaceRoute {
            monitor: 17,
            identity: workspace.drag_route_identity.capture().unwrap(),
        };
        let source = DragSource {
            hwnd: grabbed.0,
            owner: WindowsApi::window_thread_process_id(grabbed.0),
            route: route(&mut monitor.workspaces_mut()[1]),
        };
        assert_ne!(source.owner.0, 0);
        let shown = route(&mut monitor.workspaces_mut()[0]);
        let stale = route(&mut monitor.workspaces_mut()[2]);
        monitor.workspaces_mut()[2] = Workspace::default();
        let target = route(&mut monitor.workspaces_mut()[2]);
        wm.monitors_mut().push_back(monitor);

        let submit = |wm: &mut WindowManager, source, target| {
            wm.process_event(WindowManagerEvent::OverviewDrop(OverviewDrop {
                source,
                target,
            }))
        };
        let membership = |wm: &WindowManager, index: usize, hwnd| {
            wm.monitors()[0].workspaces()[index].contains_managed_window(hwnd)
        };
        let prior_bounds = raw_rect(grabbed.0).ok_or_eyre("read fixture bounds")?;
        submit(&mut wm, source, stale)?;
        submit(&mut wm, source, shown)?;
        // A newer foreground claim of the same HWND vetoes a previously
        // prepared no-follow release before touching layout or persistence.
        assert!(!commit_drop_with_foreground(
            &mut wm,
            OverviewDrop { source, target },
            || Some(grabbed.0)
        ));
        submit(
            &mut wm,
            DragSource {
                owner: (0, 0),
                ..source
            },
            target,
        )?;
        assert!(membership(&wm, 1, grabbed.0));
        assert!(!membership(&wm, 0, grabbed.0));
        assert!(!membership(&wm, 2, grabbed.0));
        assert!(!DATA_DIR.join("komorebi.hwnd.json").exists());

        submit(&mut wm, source, target)?;
        submit(&mut wm, source, target)?; // replay cannot find the old source membership
        assert!(!membership(&wm, 1, grabbed.0));
        assert!(membership(&wm, 1, peer.0));
        assert!(membership(&wm, 2, grabbed.0));
        assert!(!membership(&wm, 2, peer.0));
        assert_eq!(wm.monitors()[0].focused_workspace_idx(), 0);
        assert_eq!(raw_rect(grabbed.0), Some(prior_bounds));
        let persisted = std::fs::read_to_string(DATA_DIR.join("komorebi.hwnd.json"))?;
        assert!(persisted.contains(&grabbed.0.to_string()));
        Ok(())
    }

    #[test]
    fn drop_edges_match_the_rendered_rectangle_at_eight_times_zoom() {
        let area = Rect {
            left: 0,
            top: 0,
            right: 640,
            bottom: 480,
        };
        let (source, target) = (
            WorkspaceRoute {
                monitor: 17,
                identity: NonZeroU64::new(1).unwrap(),
            },
            WorkspaceRoute {
                monitor: 17,
                identity: NonZeroU64::new(2).unwrap(),
            },
        );
        let card = |route| WorkspaceView {
            windows: vec![],
            focused: None,
            route: Some(route),
            numbered_selection: None,
        };
        let screen = Screen {
            overlay: -7,
            view: MonitorView {
                focused: true,
                size: area,
                work_area: area,
                focused_workspace: 0,
                workspaces: vec![card(source), card(target)],
                numbered: false,
            },
            tiles: vec![
                RECT {
                    left: 10,
                    right: 40,
                    top: 15,
                    bottom: 40,
                },
                RECT {
                    left: 60,
                    right: 90,
                    top: 15,
                    bottom: 40,
                },
            ],
            scale: 1.0,
            thumbs: vec![],
            zoom_into: 0,
            zoom: 8.0,
            pan: (1965.0, 1850.0),
        };
        screen.place(1.0);
        let rendered = PAINT.lock()[&screen.overlay].0[1];
        let near_right = POINT {
            x: rendered.right - 1,
            y: rendered.top + 10,
        };
        assert!(near_right.x >= 0 && near_right.x < area.right);
        assert!(near_right.y >= 0 && near_right.y < area.bottom);
        assert_eq!(screen.uncamera(near_right).x, screen.tiles[1].right);
        let drag = DragSource {
            hwnd: 7,
            owner: (1, 2),
            route: source,
        };
        assert_eq!(screen.drop_target(near_right, drag), Some((1, target)));
        assert_eq!(
            screen.drop_target(
                POINT {
                    x: rendered.right,
                    ..near_right
                },
                drag
            ),
            None
        );
        PAINT.lock().remove(&screen.overlay);
    }
}
