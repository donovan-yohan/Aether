//! Aether: overview. Zooms out from the current workspace to every workspace of every monitor,
//! side by side, with live window thumbnails (like Hyprland's expo / niri's overview). Click a
//! workspace or a window to zoom into it; Escape, a right click or the overview key again zooms
//! back into where you were.
//!
//! Drag an ordinary tiled window onto another workspace to send it without following it.
//! Like the workspace animations, it uses a topmost overlay with DWM thumbnails; only a
//! valid drop sends a real window move. Windows of hidden workspaces are parked off-screen
//! (see `park.rs`) where DWM keeps drawing them, so their thumbnails are live too.

#[cfg(test)]
use crate::DATA_DIR;
use crate::core::DefaultLayout;
use crate::core::Layout;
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
use std::collections::VecDeque;
use std::num::NonZeroU64;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use std::time::Instant;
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
use windows::Win32::UI::WindowsAndMessaging::{
    IDC_ARROW, LoadCursorW, SWP_NOACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CLOSE,
    WM_DESTROY, WM_DISPLAYCHANGE,
};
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
    owner: (u32, u32),
    move_owner: Option<(u32, u32)>,
}

#[derive(Clone, Debug)]
pub struct WorkspaceView {
    pub windows: Vec<WindowView>,
    pub focused: Option<isize>,
    route: Option<WorkspaceRoute>,
    selection: Option<WorkspaceRoute>,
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
    Toggle(Vec<MonitorView>, Option<(isize, (u32, u32))>),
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
    Edit(Arc<Mutex<WindowManager>>, EditTarget, LayoutEdit),
}

/// Only resolved keyboard bindings enter this path. An unavailable card or layout consumes
/// an admitted binding rather than handing it to the focus-relative dispatcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutEdit {
    Select(DefaultLayout),
    MasterOrientation(&'static str),
    ToggleSplit,
    Unsupported,
}

impl LayoutEdit {
    pub(crate) fn from_binding(dispatcher: &str, arg: &str) -> Option<Self> {
        use crate::hypr::dispatch::{Action, translate};
        Some(match dispatcher.trim() {
            "setlayout" => match translate(dispatcher, arg) {
                Action::Wm(messages) => match messages.as_slice() {
                    [SocketMessage::ChangeLayout(layout)] => Self::Select(*layout),
                    _ => Self::Unsupported,
                },
                _ => Self::Unsupported,
            },
            "togglesplit" => Self::ToggleSplit,
            "layoutmsg" => match arg.trim() {
                "togglesplit" => Self::ToggleSplit,
                "orientationleft" => Self::MasterOrientation("left"),
                "orientationright" => Self::MasterOrientation("right"),
                "orientationtop" => Self::MasterOrientation("top"),
                "orientationbottom" => Self::MasterOrientation("bottom"),
                "orientationcenter" => Self::MasterOrientation("center"),
                "orientationnext" => Self::MasterOrientation("next"),
                "orientationprev" => Self::MasterOrientation("prev"),
                _ => Self::Unsupported,
            },
            // These dispatchers would act on the real workspace, never a card.
            "resizeactive" | "swapsplit" | "niri" | "scrollingcolumns" => Self::Unsupported,
            _ => return None,
        })
    }

    fn apply(self, workspace: &mut Workspace) -> color_eyre::Result<bool> {
        let layout = match self {
            Self::Unsupported => return Ok(false),
            Self::Select(layout) => layout,
            Self::MasterOrientation(side) => {
                let Some(current) = crate::hypr::master_variant(&workspace.layout) else {
                    return Ok(false);
                };
                crate::hypr::master_orientation(current, side)
            }
            Self::ToggleSplit => {
                return Ok(workspace.layout_rule().is_none()
                    && crate::hypr::toggle_overview_split(workspace));
            }
        };
        if workspace
            .layout_rule()
            .is_some_and(|rule| *rule != Layout::Default(layout))
        {
            return Ok(false);
        }
        let focused = workspace.focused_container().map(|c| c.id.clone());
        WindowManager::assign_default_layout(workspace, layout)?;
        if let Some(index) =
            focused.and_then(|id| workspace.containers().iter().position(|c| c.id == id))
        {
            workspace.focus_container(index);
        }
        Ok(true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EditTarget {
    session: u64,
    overlay: isize,
    tile: usize,
    route: WorkspaceRoute,
}

struct EditScreen {
    bounds: Rect,
    selected: usize,
    cards: Vec<(RECT, Option<WorkspaceRoute>)>,
}

#[derive(Default)]
struct EditSurface {
    session: u64,
    ready: bool,
    screens: Vec<(isize, EditScreen)>,
}

impl EditSurface {
    /// None: no overview owns this key. Some(None): owned, but not actionable.
    fn target(&self, foreground: isize, cursor: Option<POINT>) -> Option<Option<EditTarget>> {
        let keyboard = self
            .screens
            .iter()
            .find(|(overlay, _)| *overlay == foreground)?;
        if !self.ready {
            return Some(None);
        }
        let hovered = cursor.and_then(|point| {
            self.screens.iter().find_map(|(overlay, screen)| {
                let b = screen.bounds;
                let local = POINT {
                    x: point.x - b.left,
                    y: point.y - b.top,
                };
                if !(0..b.right).contains(&local.x) || !(0..b.bottom).contains(&local.y) {
                    return None;
                }
                let tile = screen.cards.iter().position(|(rect, _)| {
                    (rect.left..rect.right).contains(&local.x)
                        && (rect.top..rect.bottom).contains(&local.y)
                })?;
                Some((*overlay, screen, tile))
            })
        });
        let (overlay, screen, tile) =
            hovered.unwrap_or((keyboard.0, &keyboard.1, keyboard.1.selected));
        Some(
            screen
                .cards
                .get(tile)
                .and_then(|(_, route)| *route)
                .map(|route| EditTarget {
                    session: self.session,
                    overlay,
                    tile,
                    route,
                }),
        )
    }

    fn is_live(&self, target: EditTarget) -> bool {
        self.ready
            && self.session == target.session
            && self.screens.iter().any(|(overlay, screen)| {
                *overlay == target.overlay
                    && screen
                        .cards
                        .get(target.tile)
                        .is_some_and(|(_, route)| *route == Some(target.route))
            })
    }
}

static EDIT_SURFACE: Mutex<EditSurface> = parking_lot::const_mutex(EditSurface {
    session: 0,
    ready: false,
    screens: Vec::new(),
});

/// Return ownership separately from apply: stale, unsupported, and non-repeating input
/// must not leak into the focus-relative dispatcher or the overlay's own navigation keys.
pub(crate) fn queue_layout_edit(
    wm: &Arc<Mutex<WindowManager>>,
    edit: LayoutEdit,
    dispatch: bool,
    expected_session: Option<u64>,
) -> Option<u64> {
    let foreground = WindowsApi::foreground_window().ok()?;
    let cursor = dispatch.then(|| WindowsApi::cursor_pos().ok()).flatten();
    let (session, target) = {
        let surface = EDIT_SURFACE.lock();
        if expected_session.is_some_and(|expected| expected != surface.session) {
            return None;
        }
        (surface.session, surface.target(foreground, cursor)?)
    };
    if cursor.is_some()
        && edit != LayoutEdit::Unsupported
        && let Some(target) = target
        && CAPTURED.lock().is_none()
    {
        INPUT.lock().push(Input::Edit(Arc::clone(wm), target, edit));
    }
    Some(session)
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

fn select_workspace(
    wm: &Mutex<WindowManager>,
    screens: &[Screen],
    route: WorkspaceRoute,
    numbered: bool,
    clicked: Option<(isize, (u32, u32))>,
    original_card: bool,
) -> bool {
    // The HWNDs and their posted close/display messages belong to this thread. Do not
    // block its pump behind a WM operation (which can itself be waiting on an HWND).
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut wm = loop {
        if selection_cancelled() || !owns_foreground(screens) || Instant::now() >= deadline {
            return false;
        }
        if let Some(wm) = wm.try_lock_for(Duration::from_millis(8)) {
            break wm;
        }
    };
    if wm.is_paused
        || crate::quit::requested()
        || numbered != crate::hypr::numbered_workspaces()
        || wm
            .virtual_desktop_id
            .as_ref()
            .is_some_and(|id| crate::current_virtual_desktop().as_ref() != Some(id))
    {
        return false;
    }
    let Some((m, w)) = route.resolve_live(&wm, false) else {
        return false;
    };
    let workspace = &wm.monitors()[m].workspaces()[w];
    if clicked.is_some_and(|(hwnd, owner)| {
        owner.0 == 0
            || owner.1 == 0
            || WindowsApi::window_thread_process_id(hwnd) != owner
            || !workspace.contains_window(hwnd)
    }) {
        return false;
    }
    let changed = wm.focused_monitor_idx() != m || wm.monitors()[m].focused_workspace_idx() != w;
    if !changed && original_card && clicked.is_none() {
        return false; // ordinary dismissal hands back the original foreground (possibly unmanaged)
    }
    let target = clicked.or_else(|| {
        workspace
            .restore_focus_candidate()
            .map(|win| (win.hwnd, WindowsApi::window_thread_process_id(win.hwnd)))
    });
    let empty = workspace.is_empty();
    // No producer-side foreground sample authorizes a later WM mutation.
    if selection_cancelled() || !owns_foreground(screens) {
        return false;
    }
    if changed {
        let offset = wm.work_area_offset;
        if wm.monitors()[m].focused_workspace_idx() != w
            && !switch_overview_workspace(&mut wm, m, w, screens)
        {
            return false;
        }
        // Both indices are live under this lock. A refused switch must never leave
        // the monitor ring (or the focus notification) pointing at the refused route.
        wm.focus_existing_monitor(m);
        let monitor = &mut wm.monitors_mut()[m];
        let hmonitor = monitor.id;
        let wallpaper = monitor.wallpaper.clone();
        monitor.update_workspace_globals(w, offset);
        let workspace = &mut monitor.workspaces_mut()[w];
        let loaded = workspace.apply_wallpaper(hmonitor, &wallpaper).and_then(|()| {
            // Scrolling layout may itself park an offscreen tile. Do not lay out over
            // an app that took foreground during restore or wallpaper application.
            if !selection_cancelled() && owns_foreground(screens) {
                workspace.update_after_overview_selection()?;
            }
            Ok(())
        });
        wm.tidy_dynamic_workspaces();
        wm.update_known_hwnds();
        wm.publish_selected_workspace();
        crate::border_manager::send_notification(None);
        crate::transparency_manager::send_notification();
        crate::stackbar_manager::send_notification();
        if let Err(error) = loaded {
            tracing::warn!(%error, "could not finish loading overview selection");
            return true; // selection already changed; never hand back the old workspace's HWND
        }
    }
    // One best-effort handoff. No default activation first, no queued raise or retry.
    let can_activate = || {
        if selection_cancelled() || !owns_foreground(screens) {
            return false;
        }
        crate::hypr::special::ordinary_focus_requested();
        true
    };
    if empty && target.is_none() {
        if let Ok(hwnd) = WindowsApi::desktop_window() && can_activate() {
            let _ = unsafe { SetForegroundWindow(HWND(hwnd as _)) };
        }
    } else if let Some((hwnd, owner)) = target
        && wm.monitors()[m].workspaces()[w].contains_window(hwnd)
    {
        let handed_off = handoff_if(Some((hwnd, owner)), can_activate);
        // Retain keyboard mouse-follows-focus only for a confirmed handoff, never for
        // an explicitly clicked thumbnail or a foreground attempt Windows refused.
        if handed_off
            && changed
            && clicked.is_none()
            && wm.mouse_follows_focus
            && let Ok(rect) = WindowsApi::window_rect(hwnd)
            && !selection_cancelled()
            && WindowsApi::foreground_window().ok() == Some(hwnd)
        {
            let _ = WindowsApi::center_cursor_in_rect(&rect);
        }
    }
    changed || !selection_cancelled()
}

fn selection_cancelled() -> bool {
    pump();
    INPUT.lock().iter().any(|input| matches!(input, Input::Cancel)) || crate::quit::requested()
}

/// Show the destination first; keep the old route until the outgoing hides are admitted.
/// The overview owns the transition, so there is no second slide to finish later.
fn switch_overview_workspace(
    wm: &mut WindowManager,
    m: usize,
    to: usize,
    screens: &[Screen],
) -> bool {
    let from = wm.monitors()[m].focused_workspace_idx();
    // The WM lock keeps membership stable. An app on any already-shown workspace
    // wins over the click; an unrelated unmanaged foreground is never activated over.
    let incumbents: std::collections::HashSet<_> = wm.monitors().iter()
        .filter_map(|monitor| monitor.focused_workspace())
        .flat_map(Workspace::member_windows)
        .map(|window| window.hwnd)
        .collect();
    let can_finish = || !selection_cancelled()
        && WindowsApi::foreground_window().is_ok_and(|fg| fg != 0 && !incumbents.contains(&fg));
    if !owns_foreground(screens) {
        return false;
    }
    let mut preparing = true;
    let mut exposed = Vec::new();
    wm.monitors_mut()[m].workspaces_mut()[to].restore_visibility_with(|window| {
        preparing = preparing && can_finish();
        if preparing {
            if window.visible_workspace_owner().is_none() {
                exposed.push((window, WindowsApi::window_thread_process_id(window.hwnd)));
            }
            window.restore();
        }
    });
    let mut hidden = Vec::new();
    let finished = preparing && wm.monitors()[m].workspaces()[from].member_windows().all(|window| {
        if let Some(owner) = window.visible_workspace_owner() {
            // Native visibility is not a compare-and-swap with foreground. Sample
            // immediately before admission, not once for the whole workspace.
            if !can_finish() {
                return false;
            }
            window.hide();
            hidden.push((window, owner));
        }
        true
    });
    if finished && can_finish() {
        let monitor = &mut wm.monitors_mut()[m];
        if monitor.focus_workspace(to).is_ok() {
            crate::animation::workspace::workspace_shown_immediately(monitor.id, to);
            return true;
        }
    }
    // No monitor selection, wallpaper, launcher epoch or published route to undo.
    // Invert only our visibility writes, not sleeping stack members.
    for (window, owner) in exposed {
        // A second user choice during compensation belongs to the ordinary native
        // foreground receiver. Never park that HWND or publish the refused click for it.
        if WindowsApi::window_thread_process_id(window.hwnd) == owner
            && WindowsApi::foreground_window().ok() != Some(window.hwnd)
        {
            window.hide();
        }
    }
    for (window, owner) in hidden {
        window.restore_for_workspace_owner(owner);
    }
    crate::border_manager::send_notification(None);
    false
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
    /// overlay -> (painted rects, keyboard selection, last edited card)
    static ref PAINT: Mutex<HashMap<isize, (Vec<RECT>, usize, Option<usize>)>> = Mutex::new(HashMap::new());
}

static OVERVIEW: OnceLock<Sender<Job>> = OnceLock::new();

pub(crate) fn start(wm: Arc<Mutex<WindowManager>>) {
    OVERVIEW.get_or_init(|| {
        let (sender, receiver) = crossbeam_channel::unbounded();
        std::thread::spawn(move || run(receiver, wm));
        sender
    });
}

/// Opens the overview, or closes it when it is open
pub fn toggle(wm: &mut WindowManager) {
    let Some(sender) = OVERVIEW.get() else { return };
    let return_to = foreground_identity();
    EDIT_SURFACE.lock().ready = false;
    let snapshot = snapshot(wm);
    let _ = sender.send(Job::Toggle(snapshot, return_to));
}

fn snapshot(wm: &mut WindowManager) -> Vec<MonitorView> {
    let mut monitors = vec![];
    let numbered = crate::hypr::numbered_workspaces();
    let focused_monitor = wm.monitors.focused_idx();
    let offset = wm.work_area_offset;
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
            let shown = idx == focused_workspace;
            let drop_allowed = !blocked && accepts_drop(&monitor.workspaces()[idx]);
            if !shown && drop_allowed {
                monitor.update_workspace_globals(idx, offset);
            }
            let workspace = &mut monitor.workspaces_mut()[idx];
            let selection = if !blocked {
                let identity = if numbered {
                    &mut workspace.numbered_overview_identity
                } else {
                    &mut workspace.drag_route_identity
                };
                identity.capture().map(|identity| WorkspaceRoute {
                    monitor: monitor_id,
                    identity,
                })
            } else {
                None
            };
            let route = selection.filter(|_| drop_allowed);
            let projection = (!shown && route.is_some()).then(|| workspace.project_tiles());
            let mut view = workspace_view(workspace, work_area, shown, route, projection.as_deref());
            view.selection = selection;
            workspaces.push(view);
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

fn workspace_view(
    workspace: &Workspace,
    work_area: Rect,
    shown: bool,
    route: Option<WorkspaceRoute>,
    projection: Option<&[Option<Rect>]>,
) -> WorkspaceView {
    let mut windows = vec![];

    let tiles = workspace.containers().len();
    let layout_is_current = workspace.latest_layout.len() == tiles;
    for (c_idx, container) in workspace.containers.elements().iter().enumerate() {
        let Some(window) = container.focused_window() else {
            continue;
        };
        // the shown workspace: where the window really is; a hidden one: its tile
        let rect = if let Some(projection) = projection {
            let Some(rect) = projection.get(c_idx).copied().flatten() else {
                continue;
            };
            rect
        } else if shown {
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
        let owner = WindowsApi::window_thread_process_id(window.hwnd);
        let move_owner = (route.is_some() && !container.locked && container.windows().len() == 1)
            .then_some(owner)
            .filter(|owner| owner.0 != 0 && owner.1 != 0);
        windows.push(WindowView {
            hwnd: window.hwnd,
            rect,
            owner,
            move_owner,
        });
    }

    if let Some(monocle) = &workspace.monocle_container
        && let Some(window) = monocle.focused_window()
    {
        windows.push(WindowView {
            hwnd: window.hwnd,
            rect: work_area,
            owner: WindowsApi::window_thread_process_id(window.hwnd),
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
            owner: WindowsApi::window_thread_process_id(window.hwnd),
            move_owner: None,
        });
    }

    let focused = workspace
        .focused_container()
        .and_then(|c| c.focused_window())
        .map(|w| w.hwnd);
    windows.retain(|w| w.rect.right > 0 && w.rect.bottom > 0);
    WorkspaceView {
        windows,
        focused,
        route,
        selection: None,
    }
}

fn commit_layout_edit(
    wm: &mut WindowManager,
    is_live: impl FnOnce(EditTarget) -> bool,
    target: EditTarget,
    edit: LayoutEdit,
) -> color_eyre::Result<Option<WorkspaceView>> {
    if wm.is_paused
        || crate::quit::requested()
        || wm.virtual_desktop_id.as_ref().is_some_and(|desktop| {
            crate::current_virtual_desktop().as_ref() != Some(desktop)
        })
    {
        return Ok(None);
    }
    let Some((m, w)) = target.route.resolve(wm) else {
        return Ok(None);
    };
    if !is_live(target) {
        return Ok(None);
    }
    let offset = wm.work_area_offset;
    let monitor = &mut wm.monitors_mut()[m];
    let shown = monitor.focused_workspace_idx() == w;
    let work_area = monitor.work_area_size;
    let previous_globals = monitor.workspaces()[w].globals;
    monitor.update_workspace_globals(w, offset);
    let workspace = &mut monitor.workspaces_mut()[w];
    match edit.apply(workspace) {
        Ok(true) => {}
        refused => {
            workspace.globals = previous_globals;
            return refused.map(|_| None);
        }
    }
    let projection = if shown {
        workspace.update_overview_tiles()?
    } else {
        workspace.project_tiles()
    };
    Ok(Some(workspace_view(
        workspace,
        work_area,
        shown,
        Some(target.route),
        Some(&projection),
    )))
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

fn point_of(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    }
}

extern "system" fn callback(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_DESTROY if !EDIT_SURFACE.lock().screens.iter().any(|(overlay, _)| *overlay == hwnd.0 as isize) => LRESULT(0),
        WM_CLOSE | WM_DISPLAYCHANGE | WM_DESTROY => {
            // One window per display, one session. Never let DefWindowProc close just one
            // HWND, leaving its peers, routing and capture waiting for input.
            EDIT_SURFACE.lock().ready = false;
            INPUT.lock().push(Input::Cancel);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !EDIT_SURFACE.lock().ready {
                return LRESULT(0);
            }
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
            EDIT_SURFACE.lock().ready = false;
            INPUT.lock().push(Input::Cancel);
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            EDIT_SURFACE.lock().ready = false;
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
                if let Some((tiles, highlighted, edited)) = PAINT.lock().get(&(hwnd.0 as isize)) {
                    for (index, colour, outset) in [
                        (Some(*highlighted), HIGHLIGHT, 2),
                        (*edited, 0x00AC_E187, 5),
                    ] {
                        if let Some(tile) = index.and_then(|index| tiles.get(index)) {
                            let brush = CreateSolidBrush(COLORREF(colour));
                            for grow in outset..outset + 3 {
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
                    }
                }
                if let Some((overlay, target)) = *DROP_TARGET.lock()
                    && overlay == hwnd.0 as isize
                    && let Some(tile) = PAINT
                        .lock()
                        .get(&overlay)
                        .and_then(|(tiles, _, _)| tiles.get(target))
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
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.ok()?,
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
    /// Last destination submitted to DWM, in signed overlay-client pixels.
    presented: std::cell::Cell<RECT>,
    /// the visible frame inside the window (crops the invisible resize borders)
    source: RECT,
    workspace: usize,
    window: Option<(isize, (u32, u32))>,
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
        let movable = view.hit(point).and_then(|(ws, window)| {
            let window = window?;
            let hwnd = window.0;
            let workspace = &view.view.workspaces[ws];
            let owner = workspace
                .windows
                .iter()
                .find(|w| w.hwnd == hwnd)?
                .move_owner?;
            let thumb = view
                .thumbs
                .iter()
                .find(|t| t.window == Some(window) && t.workspace == ws)?;
            let mut rect = thumb.presented.get();
            rect.left -= point.x;
            rect.right -= point.x;
            rect.top -= point.y;
            rect.bottom -= point.y;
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
    if captured.is_some_and(|(overlay, ..)| unsafe { GetCapture() }.0 as isize == overlay) {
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
    edited: Option<usize>,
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
            && let Some(raw) = raw_rect(wallpaper)
            && let Ok(id) =
                unsafe { DwmRegisterThumbnail(HWND(overlay as _), HWND(wallpaper as _)) }
        {
            thumbs.push(Thumb {
                presented: Default::default(),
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
                window: None,
            });
        }
        for (ws_idx, workspace) in view.workspaces.iter().enumerate() {
            // the wallpaper behind each workspace
            if let Some(wallpaper) = crate::animation::workspace::wallpaper_for(wa)
                && let Some(raw) = raw_rect(wallpaper)
                && let Ok(id) =
                    unsafe { DwmRegisterThumbnail(HWND(overlay as _), HWND(wallpaper as _)) }
            {
                thumbs.push(Thumb {
                    presented: Default::default(),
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
                    window: None,
                });
            }

            Self::register_windows(overlay, wa, ws_idx, workspace, &mut thumbs);
        }

        let zoom_into = view.focused_workspace;
        Some(Self {
            overlay,
            view,
            tiles,
            scale,
            thumbs,
            zoom_into,
            edited: None,
            zoom: 1.0,
            pan: (0.0, 0.0),
        })
    }

    fn register_windows(
        overlay: isize,
        wa: Rect,
        ws_idx: usize,
        workspace: &WorkspaceView,
        thumbs: &mut Vec<Thumb>,
    ) {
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
                presented: Default::default(),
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
                window: Some((window.hwnd, window.owner)),
            });
        }
    }

    fn refresh_card(&mut self, tile: usize, mut workspace: WorkspaceView) {
        workspace.selection = self.view.workspaces[tile].selection;
        self.thumbs.retain(|thumb| {
            let keep = thumb.workspace != tile || thumb.window.is_none();
            if !keep {
                let _ = unsafe { DwmUnregisterThumbnail(thumb.id) };
            }
            keep
        });
        Self::register_windows(
            self.overlay,
            self.view.work_area,
            tile,
            &workspace,
            &mut self.thumbs,
        );
        self.view.workspaces[tile] = workspace;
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
            let destination = to_rect(l, t, r, b);
            update(thumb.id, destination, thumb.source);
            thumb.presented.set(destination);
        }

        if e == 1.0
            && let Some((_, screen)) = EDIT_SURFACE
                .lock()
                .screens
                .iter_mut()
                .find(|(overlay, _)| *overlay == self.overlay)
        {
            screen.selected = self.zoom_into;
            screen.cards = tiles
                .iter()
                .copied()
                .zip(self.view.workspaces.iter().map(|workspace| workspace.route))
                .collect();
        }
        PAINT
            .lock()
            .insert(self.overlay, (tiles, self.zoom_into, self.edited));
        unsafe {
            let _ = InvalidateRect(Some(HWND(self.overlay as _)), None, false);
        }
    }

    fn painted_tile_at(&self, point: POINT) -> Option<usize> {
        PAINT.lock().get(&self.overlay)?.0.iter().position(|rect| {
            (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
        })
    }

    fn drop_target(&self, point: POINT, source: DragSource) -> Option<(usize, WorkspaceRoute)> {
        let index = self.painted_tile_at(point)?;
        if index == self.view.focused_workspace {
            return None;
        }
        let route = self.view.workspaces.get(index)?.route;
        gesture::different_target(source.route, route).map(|route| (index, route))
    }

    /// (workspace, window) under a point of the overlay, when zoomed out
    fn hit(&self, point: POINT) -> Option<(usize, Option<(isize, (u32, u32))>)> {
        let ws = self.painted_tile_at(point)?;
        // Match the submitted rectangles and registration order, not a second
        // rounded inverse transform. An ineligible topmost window still occludes.
        let window = self.thumbs.iter().rev().find_map(|thumb| {
            let window = thumb.window?;
            let r = thumb.presented.get();
            (thumb.workspace == ws
                && (r.left..r.right).contains(&point.x)
                && (r.top..r.bottom).contains(&point.y))
            .then_some(window)
        });
        Some((ws, window))
    }

    fn destroy(self) {
        for thumb in &self.thumbs {
            let _ = unsafe { DwmUnregisterThumbnail(thumb.id) };
        }
        PAINT.lock().remove(&self.overlay);
        EDIT_SURFACE.lock().screens.retain(|(overlay, _)| *overlay != self.overlay);
        // DestroyWindow synchronously re-enters the WndProc. The hook no longer owns this HWND.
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

fn foreground_identity() -> Option<(isize, (u32, u32))> {
    let hwnd = WindowsApi::foreground_window().ok()?;
    let owner = WindowsApi::window_thread_process_id(hwnd);
    (owner.0 != 0 && owner.1 != 0).then_some((hwnd, owner))
}

fn owns_foreground(screens: &[Screen]) -> bool {
    WindowsApi::foreground_window()
        .ok()
        .is_some_and(|hwnd| screens.iter().any(|s| s.overlay == hwnd))
}

// Activation is best-effort. Never retry after teardown or unlock/attach another input thread.
fn restore_if_owned(screens: &[Screen], target: Option<(isize, (u32, u32))>) -> bool {
    handoff_if(target, || owns_foreground(screens))
}

fn handoff_if(
    target: Option<(isize, (u32, u32))>,
    allowed: impl FnOnce() -> bool,
) -> bool {
    if let Some((hwnd, owner)) = target
        && !crate::park::is_parked(hwnd)
        && (crate::Window { hwnd }).visible_workspace_owner() == Some(owner)
        && allowed()
        && WindowsApi::window_thread_process_id(hwnd) == owner
    {
        return unsafe { SetForegroundWindow(HWND(hwnd as _)) }.as_bool();
    }
    false
}

fn run(receiver: Receiver<Job>, wm: Arc<Mutex<WindowManager>>) {
    while let Ok(job) = receiver.recv() {
        let Job::Toggle(views, return_to) = job;
        INPUT.lock().clear();
        let expected_screens = views.len();
        let previous = return_to.map(|(hwnd, _)| hwnd);
        let mut screens: Vec<Screen> = views.into_iter().filter_map(Screen::new).collect();
        if screens.is_empty() || screens.len() != expected_screens {
            // Do not compact the snapshot: legacy card indices identify monitor slots.
            for screen in screens {
                screen.destroy();
            }
            continue;
        }

        {
            let mut surface = EDIT_SURFACE.lock();
            surface.session += 1;
            surface.ready = false;
            surface.screens = screens
                .iter()
                .map(|s| {
                    (
                        s.overlay,
                        EditScreen {
                            bounds: s.view.size,
                            selected: s.zoom_into,
                            cards: Vec::new(),
                        },
                    )
                })
                .collect();
        }

        // show at e = 0 (identical to the screen), then zoom out
        let mut shown = true;
        for screen in &screens {
            screen.place(0.0);
            unsafe {
                shown &= SetWindowPos(
                    HWND(screen.overlay as _),
                    Some(HWND_TOPMOST),
                    screen.view.size.left,
                    screen.view.size.top,
                    screen.view.size.right,
                    screen.view.size.bottom,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                )
                .is_ok();
            }
        }
        let keys = screens
            .iter()
            .find(|s| s.view.focused)
            .map_or(screens[0].overlay, |s| s.overlay);
        // Showing the other topmost windows is presentation, not a request for keyboard focus.
        // Do not open over a different app selected while thumbnails were being prepared.
        if shown && return_to.is_some() && return_to == foreground_identity()
            && !INPUT.lock().iter().any(|input| matches!(input, Input::Cancel))
        {
            let _ = unsafe { SetForegroundWindow(HWND(keys as _)) };
        }
        if shown && owns_foreground(&screens) {
            animate(&screens, true);
        }
        // Preserve dismissal during the opening animation. Other input starts at rest.
        INPUT.lock().retain(|event| matches!(event, Input::Cancel));
        EDIT_SURFACE.lock().ready = shown && owns_foreground(&screens) && INPUT.lock().is_empty();

        // wait for a choice
        let mut chosen = None;
        let mut press: Option<Press> = None;
        let mut intent = None;
        let mut edits = VecDeque::<(Arc<Mutex<WindowManager>>, EditTarget, LayoutEdit)>::new();
        'wait: loop {
            pump();
            if !matches!(receiver.try_recv(), Err(crossbeam_channel::TryRecvError::Empty))
                || !shown || !owns_foreground(&screens)
            {
                break 'wait;
            }
            let inputs = std::mem::take(&mut *INPUT.lock());
            // A monitor change/close supersedes hit tests against the old surfaces,
            // even when those input messages happened to arrive in the same pump.
            if inputs.iter().any(|input| matches!(input, Input::Cancel)) {
                break 'wait;
            }
            for input in inputs {
                match input {
                    Input::Cancel => break 'wait,
                    Input::LostCapture => {
                        press = None;
                        highlight_target(None);
                    }
                    Input::Press(overlay, point) => {
                        if let Some(index) = screens.iter().position(|s| s.overlay == overlay) {
                            edits.clear();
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
                        for screen in &mut screens {
                            screen.edited = None;
                        }
                        if let Some(screen) = screens.iter_mut().find(|s| s.overlay == overlay) {
                            let last = screen.tiles.len().saturating_sub(1) as i32;
                            screen.zoom_into =
                                (screen.zoom_into as i32 + step).clamp(0, last) as usize;
                        }
                        for screen in &screens {
                            screen.place(1.0);
                        }
                    }
                    Input::Choose(overlay) => {
                        if let Some(m) = screens.iter().position(|s| s.overlay == overlay) {
                            chosen = Some((m, screens[m].zoom_into, None));
                            break 'wait;
                        }
                    }
                    Input::Edit(wm, target, edit) => {
                        if press.is_none() {
                            edits.push_back((wm, target, edit));
                        }
                    }
                }
            }
            while let Some((wm, target, edit)) = edits.front() {
                // Never wait on a WM operation that might be waiting for this window's pump.
                let Some(mut wm) = wm.try_lock() else { break };
                let result = commit_layout_edit(
                    &mut wm,
                    |target| {
                        let foreground = WindowsApi::foreground_window().ok();
                        let surface = EDIT_SURFACE.lock();
                        surface.is_live(target)
                            && surface
                                .screens
                                .iter()
                                .any(|(overlay, _)| Some(*overlay) == foreground)
                    },
                    *target,
                    *edit,
                );
                drop(wm);
                let target = *target;
                edits.pop_front();
                match result {
                    Ok(Some(workspace)) => {
                        for screen in &mut screens {
                            screen.edited = None;
                        }
                        if let Some(screen) = screens
                            .iter_mut()
                            .find(|screen| screen.overlay == target.overlay)
                        {
                            screen.refresh_card(target.tile, workspace);
                            screen.edited = Some(target.tile);
                        }
                        for screen in &screens {
                            screen.place(1.0);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => tracing::warn!(%error, "overview layout edit failed"),
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }

        EDIT_SURFACE.lock().ready = false;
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

        // A rejected selection is a dismissal. Keep the overlays alive through the actual
        // WM decision; a queued command or a successful socket write is not a handoff.
        let selection = chosen.and_then(|(m, card, window)| {
            let screen = screens.get_mut(m)?;
            let route = screen.view.workspaces.get(card)?.selection?;
            let original_card = screen.view.focused && screen.view.focused_workspace == card;
            screen.zoom_into = card;
            Some((route, screen.view.numbered, window, original_card))
        });
        if owns_foreground(&screens) {
            animate(&screens, false);
        }
        if !selection.is_some_and(|(route, numbered, clicked, original_card)| {
            !selection_cancelled()
                && select_workspace(&wm, &screens, route, numbered, clicked, original_card)
        }) {
            restore_if_owned(&screens, return_to);
        }
        for screen in screens.drain(..) {
            screen.destroy();
        }
        // toggles which came in while it was closing
        while receiver.try_recv().is_ok() {}
    }
}

#[cfg(all(test, target_pointer_width = "64"))]
mod cursor_tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{GCLP_HCURSOR, GetClassLongPtrW};

    #[test]
    fn hidden_overview_class_owns_the_shared_system_arrow() {
        let hwnd = HWND(create_overlay(Rect { left: 0, top: 0, right: 32, bottom: 32 })
            .expect("create hidden overview") as _);
        unsafe {
            let actual = GetClassLongPtrW(hwnd, GCLP_HCURSOR);
            DestroyWindow(hwnd).expect("retire hidden overview");
            assert_eq!(actual, LoadCursorW(None, IDC_ARROW).unwrap().0 as usize);
        }
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;
    use crate::{Window, container::Container, monitor::Monitor};
    use color_eyre::eyre::OptionExt;

    const BOUNDS: Rect = Rect {
        left: 0,
        top: 0,
        right: 800,
        bottom: 600,
    };

    fn route(monitor: isize, value: u64) -> WorkspaceRoute {
        WorkspaceRoute {
            monitor,
            identity: NonZeroU64::new(value).unwrap(),
        }
    }

    fn card(x: i32, route: Option<WorkspaceRoute>) -> (RECT, Option<WorkspaceRoute>) {
        (
            RECT {
                left: x,
                top: 60,
                right: x + 100,
                bottom: 160,
            },
            route,
        )
    }

    #[test]
    fn pointer_wins_and_invalid_pointer_does_not_fall_back() {
        let keyboard = route(17, 21);
        let pointer = route(18, 22);
        let mut surface = EditSurface {
            session: 7,
            ready: true,
            screens: vec![
                (
                    301,
                    EditScreen {
                        bounds: BOUNDS,
                        selected: 1,
                        cards: vec![card(0, None), card(120, Some(keyboard))],
                    },
                ),
                (
                    302,
                    EditScreen {
                        bounds: Rect {
                            left: -800,
                            ..BOUNDS
                        },
                        selected: 0,
                        cards: vec![card(0, Some(pointer)), card(120, None)],
                    },
                ),
            ],
        };
        let selected = |x| surface.target(301, Some(POINT { x, y: 90 }));
        let captured = selected(-785).flatten().unwrap();
        assert_eq!(
            captured.route, pointer,
            "pointer card on the other monitor wins"
        );
        assert_eq!(captured.overlay, 302);
        assert_eq!(
            selected(-680),
            Some(None),
            "invalid hover does not try the selected card"
        );
        assert_eq!(
            selected(-692).flatten().unwrap().route,
            keyboard,
            "card gap uses keyboard selection"
        );
        assert_eq!(
            surface.target(999, Some(POINT { x: -785, y: 90 })),
            None,
            "app foreground uses normal dispatch"
        );

        surface.ready = false;
        assert_eq!(surface.target(301, None), Some(None));
        assert!(!surface.is_live(captured));
        surface.session += 1;
        surface.ready = true;
        assert!(
            !surface.is_live(captured),
            "same HWND/card in a reopened session is not the old target"
        );
        let fresh = surface
            .target(301, Some(POINT { x: -785, y: 90 }))
            .flatten()
            .unwrap();
        surface.screens[1].1.cards[0].1 = Some(route(18, 23));
        assert!(
            !surface.is_live(fresh),
            "new route in the same card retires the captured intent"
        );
    }

    struct FixtureForeground(Option<isize>);
    impl Drop for FixtureForeground {
        fn drop(&mut self) {
            crate::windows_api::FIXTURE_FOREGROUND.set(self.0);
        }
    }

    struct FixtureWindow(isize);
    impl Drop for FixtureWindow {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(HWND(self.0 as _)) };
        }
    }

    #[test]
    fn hidden_edit_updates_only_the_exact_route_and_projects_real_tiles_without_hwnd_movement()
    -> color_eyre::Result<()> {
        let one = FixtureWindow(create_overlay(BOUNDS).ok_or_eyre("create fixture 1")?);
        let two = FixtureWindow(create_overlay(BOUNDS).ok_or_eyre("create fixture 2")?);
        let geometry = || [raw_rect(one.0).unwrap(), raw_rect(two.0).unwrap()];
        let before = geometry();
        let (_sender, receiver) = crossbeam_channel::unbounded();
        let mut wm = WindowManager::new(receiver, Some(DATA_DIR.join("overview-edit.sock")))?;
        let _ = wm.monitors_mut().clear();
        wm.virtual_desktop_id = None;
        wm.mouse_follows_focus = true;
        for id in [17, 18] {
            let mut monitor = Monitor::placeholder();
            monitor.id = id;
            monitor.size = BOUNDS;
            monitor.work_area_size = BOUNDS;
            monitor.workspaces_mut().resize_with(2, Workspace::default);
            for workspace in monitor.workspaces_mut() {
                workspace.layout = Layout::Default(DefaultLayout::Columns);
                workspace.tile = true;
                workspace.workspace_padding = Some(12);
                workspace.container_padding = Some(9);
            }
            wm.monitors_mut().push_back(monitor);
        }
        let shown = create_overlay(BOUNDS)
            .map(FixtureWindow)
            .ok_or_eyre("create foreground witness")?;
        let system_foreground =
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        let _foreground_override = FixtureForeground(
            crate::windows_api::FIXTURE_FOREGROUND.replace(Some(shown.0)),
        );
        let foreground = WindowsApi::foreground_window()?;
        let model_focus = wm.focused_monitor_idx();
        let work = &mut wm.monitors_mut()[1].workspaces_mut()[1];
        for hwnd in [one.0, two.0] {
            let mut container = Container::default();
            container.add_window(Window { hwnd });
            work.add_container_to_back(container);
        }
        let focused = work.focused_container_idx();
        let latest = work.latest_layout.clone();
        let route = WorkspaceRoute {
            monitor: 18,
            identity: work.drag_route_identity.capture().unwrap(),
        };
        let surface = EditSurface {
            session: 1,
            ready: true,
            screens: vec![(
                42,
                EditScreen {
                    bounds: BOUNDS,
                    selected: 0,
                    cards: vec![card(0, Some(route))],
                },
            )],
        };
        let target = surface.target(42, None).flatten().unwrap();
        let edit = LayoutEdit::from_binding("setlayout", "ROWS").unwrap();
        let projected =
            commit_layout_edit(&mut wm, |target| surface.is_live(target), target, edit)?
                .ok_or_eyre("edit not applied")?;
        assert_eq!(projected.route, Some(route));
        assert_eq!(projected.windows.len(), 2);
        let work = &wm.monitors()[1].workspaces()[1];
        assert_eq!(work.layout, Layout::Default(DefaultLayout::Rows));
        assert_eq!(
            work.latest_layout, latest,
            "projection is not an actual placement history"
        );
        assert_eq!(work.focused_container_idx(), focused);
        let mut expected = Layout::Default(DefaultLayout::Rows)
            .as_boxed_arrangement()
            .calculate(
                &work.layout_area(),
                std::num::NonZeroUsize::new(2).unwrap(),
                Some(9),
                None,
                &work.resize_dimensions,
                focused,
                work.effective_layout_options(),
                &latest,
            );
        for rect in &mut expected {
            rect.add_padding(work.globals.border_offset);
            rect.add_padding(work.globals.border_width);
        }
        assert_eq!(
            projected.windows.iter().map(|w| w.rect).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            projected.windows[0].rect.left, projected.windows[1].rect.left,
            "rows share x"
        );
        assert!(
            projected.windows[0].rect.top < projected.windows[1].rect.top,
            "rows differ in y"
        );
        for (m, monitor) in wm.monitors().iter().enumerate() {
            assert_eq!(monitor.focused_workspace_idx(), 0);
            for (w, workspace) in monitor.workspaces().iter().enumerate() {
                if (m, w) != (1, 1) {
                    assert_eq!(workspace.layout, Layout::Default(DefaultLayout::Columns));
                }
            }
        }
        assert_eq!(wm.focused_monitor_idx(), model_focus);
        assert_eq!(WindowsApi::foreground_window()?, foreground);
        assert_eq!(
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() },
            system_foreground
        );
        assert_eq!(geometry(), before);
        assert!(!crate::placement_lane::is_pending(one.0));
        assert!(!crate::placement_lane::is_pending(two.0));

        // A replacement at the same index has never owned the route captured by the key.
        let replaced = &mut wm.monitors_mut()[1].workspaces_mut()[1];
        *replaced = Workspace::default();
        let unchanged = replaced.layout.clone();
        assert!(
            commit_layout_edit(&mut wm, |target| surface.is_live(target), target, edit)?.is_none()
        );
        assert_eq!(wm.monitors()[1].workspaces()[1].layout, unchanged);
        assert_eq!(
            wm.monitors()[0].workspaces()[0].layout,
            Layout::Default(DefaultLayout::Columns)
        );

        let wm = Arc::new(Mutex::new(wm));
        assert!(queue_layout_edit(&wm, edit, true, None).is_none(), "no overview owns this input");
        crate::hypr::binds::run(&wm, "setlayout", "grid");
        let wm = wm.lock();
        assert_eq!(
            wm.monitors()[0].workspaces()[0].layout,
            Layout::Default(DefaultLayout::Grid)
        );
        assert_eq!(wm.monitors()[1].workspaces()[1].layout, unchanged);
        Ok(())
    }

    #[test]
    fn only_known_layout_and_orientation_bindings_are_admitted() {
        assert_eq!(
            LayoutEdit::from_binding("setlayout", "dwindle"),
            Some(LayoutEdit::Select(DefaultLayout::BSP))
        );
        assert_eq!(
            LayoutEdit::from_binding("layoutmsg", "orientationnext"),
            Some(LayoutEdit::MasterOrientation("next"))
        );
        assert_eq!(
            LayoutEdit::from_binding("layoutmsg", "togglesplit"),
            Some(LayoutEdit::ToggleSplit)
        );
        for (d, a) in [
            ("setlayout", "bad"),
            ("layoutmsg", "orientationbanana"),
            ("layoutmsg", "mfact exact 0.5"),
            ("layoutmsg", "swapwithmaster"),
            ("resizeactive", "-20 0"),
            ("swapsplit", ""),
            ("niri", "maximize-column"),
            ("scrollingcolumns", "next"),
        ] {
            assert_eq!(LayoutEdit::from_binding(d, a), Some(LayoutEdit::Unsupported));
        }
        assert_eq!(LayoutEdit::from_binding("exec", "setlayout rows"), None);
        let mut work = Workspace {
            layout: Layout::Default(DefaultLayout::Columns),
            ..Workspace::default()
        };
        assert!(!LayoutEdit::ToggleSplit.apply(&mut work).unwrap());
        assert_eq!(work.layout_flip, None);
        assert!(
            !LayoutEdit::MasterOrientation("right")
                .apply(&mut work)
                .unwrap()
        );
        work.layout = Layout::Default(DefaultLayout::VerticalStack);
        assert!(
            LayoutEdit::MasterOrientation("right")
                .apply(&mut work)
                .unwrap()
        );
        assert_eq!(
            work.layout,
            Layout::Default(DefaultLayout::RightMainVerticalStack)
        );
    }

    #[test]
    fn togglesplit_rotates_only_the_focused_parent_in_a_dwindle_tree() {
        let mut work = Workspace::default();
        work.layout = Layout::Default(DefaultLayout::BSP);
        work.layout_options = Some(crate::core::LayoutOptions {
            scrolling: None,
            grid: None,
            column_ratios: None,
            row_ratios: None,
            dwindle: Some(Default::default()),
        });
        work.globals.work_area = BOUNDS;
        for hwnd in [1001, 1002, 1003] {
            let mut container = Container::default();
            container.add_window(Window { hwnd });
            work.add_container_to_back(container);
        }
        work.focus_container(2);
        let ids: Vec<_> = work.containers().iter().map(|c| c.id.clone()).collect();
        crate::dwindle_tree::insert(&ids[..2], &ids, &ids[1], &ids[2], false, false, 0, &[]);
        let before = work.project_tiles();
        assert!(LayoutEdit::ToggleSplit.apply(&mut work).unwrap());
        let after = work.project_tiles();
        assert_eq!(before[0], after[0], "unrelated parent split stays put");
        let (a, b) = (before[1].unwrap(), before[2].unwrap());
        assert_eq!(a.left, b.left);
        assert_ne!(a.top, b.top);
        let (a, b) = (after[1].unwrap(), after[2].unwrap());
        assert_eq!(a.top, b.top);
        assert_ne!(a.left, b.left);
        assert_eq!(work.layout_flip, None);
        assert_eq!(work.focused_container_idx(), 2);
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
            selection: None,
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
            edited: None,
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
