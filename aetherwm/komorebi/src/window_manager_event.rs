use std::fmt::Display;
use std::fmt::Formatter;

use serde::Deserialize;
use serde::Serialize;

use crate::OBJECT_NAME_CHANGE_ON_LAUNCH;
use crate::OBJECT_NAME_CHANGE_TITLE_IGNORE_LIST;
use crate::REGEX_IDENTIFIERS;
use crate::window::Window;
use crate::window::should_act;
use crate::winevent::WinEvent;

pub use crate::modifier_drag_route::ModifierRelease;

/// Input intent must survive independently of the native rectangle at apply time.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum ModifierDragKind {
    Move { owner: (u32, u32) },
    /// Actual width/height changes from the press frame, not cursor deltas.
    Resize {
        owner: (u32, u32),
        delta: (i32, i32),
        /// Press-time edges: -1 left/top, 1 right/bottom, 0 untouched.
        edges: (i8, i8),
    },
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(tag = "type", content = "content")]
pub enum WindowManagerEvent {
    Destroy(WinEvent, Window),
    FocusChange(WinEvent, Window),
    Hide(WinEvent, Window),
    Cloak(WinEvent, Window),
    Minimize(WinEvent, Window),
    Show(WinEvent, Window),
    Uncloak(WinEvent, Window),
    MoveResizeStart(WinEvent, Window),
    MoveResizeEnd(WinEvent, Window),
    /// Internal mouse-hook completion carrying the captured target, or a cancellation to retile.
    #[serde(skip)]
    ModifierDragEnd(Window, ModifierRelease, ModifierDragKind),
    /// Internal native visibility settlement, never a window or subscriber event.
    #[serde(skip)]
    DesktopRevealSettled(std::num::NonZeroU64),
    #[serde(skip)]
    OverviewDrop(crate::overview::OverviewDrop),
    /// Native identity captured at hook ingress; no route is selected here.
    #[serde(skip)]
    TopLevelObservation(WinEvent, Window, (u32, u32), u64),
    MouseCapture(WinEvent, Window),
    Manage(Window),
    Unmanage(Window),
    /// Explicit command, not animated close; retain the native owner across the queue.
    #[serde(skip)]
    UnmanageExplicit(Window, (u32, u32)),
    Raise(Window),
    TitleUpdate(WinEvent, Window),
}

impl Display for WindowManagerEvent {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Manage(window) => {
                write!(f, "Manage (Window: {window})")
            }
            Self::Unmanage(window) | Self::UnmanageExplicit(window, _) => {
                write!(f, "Unmanage (Window: {window})")
            }
            Self::Destroy(winevent, window) => {
                write!(f, "Destroy (WinEvent: {winevent}, Window: {window})")
            }
            Self::FocusChange(winevent, window) => {
                write!(f, "FocusChange (WinEvent: {winevent}, Window: {window})",)
            }
            Self::Hide(winevent, window) => {
                write!(f, "Hide (WinEvent: {winevent}, Window: {window})")
            }
            Self::Cloak(winevent, window) => {
                write!(f, "Cloak (WinEvent: {winevent}, Window: {window})")
            }
            Self::Minimize(winevent, window) => {
                write!(f, "Minimize (WinEvent: {winevent}, Window: {window})")
            }
            Self::Show(winevent, window) => {
                write!(f, "Show (WinEvent: {winevent}, Window: {window})")
            }
            Self::Uncloak(winevent, window) => {
                write!(f, "Uncloak (WinEvent: {winevent}, Window: {window})")
            }
            Self::MoveResizeStart(winevent, window) => {
                write!(
                    f,
                    "MoveResizeStart (WinEvent: {winevent}, Window: {window})",
                )
            }
            Self::MoveResizeEnd(winevent, window) => {
                write!(f, "MoveResizeEnd (WinEvent: {winevent}, Window: {window})",)
            }
            Self::ModifierDragEnd(window, release, kind) => {
                write!(f, "ModifierDragEnd (Window: {window}, Release: {release:?}, Kind: {kind:?})")
            }
            Self::DesktopRevealSettled(visit) => write!(f, "DesktopRevealSettled ({visit})"),
            Self::OverviewDrop(intent) => write!(f, "OverviewDrop ({})", intent.hwnd()),
            Self::TopLevelObservation(event, window, ..) => write!(f, "{event} (Window: {window})"),
            Self::MouseCapture(winevent, window) => {
                write!(f, "MouseCapture (WinEvent: {winevent}, Window: {window})",)
            }
            Self::Raise(window) => {
                write!(f, "Raise (Window: {window})")
            }
            Self::TitleUpdate(winevent, window) => {
                write!(f, "TitleUpdate (WinEvent: {winevent}, Window: {window})")
            }
        }
    }
}

impl WindowManagerEvent {
    pub const fn window(self) -> Window {
        match self {
            Self::DesktopRevealSettled(_) => Window { hwnd: 0 },
            Self::OverviewDrop(intent) => Window { hwnd: intent.hwnd() },
            Self::Destroy(_, window)
            | Self::FocusChange(_, window)
            | Self::Hide(_, window)
            | Self::Cloak(_, window)
            | Self::Minimize(_, window)
            | Self::Show(_, window)
            | Self::Uncloak(_, window)
            | Self::MoveResizeStart(_, window)
            | Self::MoveResizeEnd(_, window)
            | Self::ModifierDragEnd(window, ..)
            | Self::TopLevelObservation(_, window, ..)
            | Self::MouseCapture(_, window)
            | Self::Raise(window)
            | Self::Manage(window)
            | Self::Unmanage(window)
            | Self::UnmanageExplicit(window, _)
            | Self::TitleUpdate(_, window) => window,
        }
    }

    pub const fn hwnd(self) -> isize {
        self.window().hwnd
    }

    pub const fn title(self) -> &'static str {
        match self {
            WindowManagerEvent::Destroy(_, _) => "Destroy",
            WindowManagerEvent::FocusChange(_, _) => "FocusChange",
            WindowManagerEvent::Hide(_, _) => "Hide",
            WindowManagerEvent::Cloak(_, _) => "Cloak",
            WindowManagerEvent::Minimize(_, _) => "Minimize",
            WindowManagerEvent::Show(_, _) => "Show",
            WindowManagerEvent::Uncloak(_, _) => "Uncloak",
            WindowManagerEvent::MoveResizeStart(_, _) => "MoveResizeStart",
            WindowManagerEvent::MoveResizeEnd(_, _) => "MoveResizeEnd",
            WindowManagerEvent::ModifierDragEnd(..) => "ModifierDragEnd",
            WindowManagerEvent::DesktopRevealSettled(_) => "DesktopRevealSettled",
            Self::OverviewDrop(_) => "OverviewDrop",
            Self::TopLevelObservation(WinEvent::ObjectShow, ..) => "Show",
            Self::TopLevelObservation(..) => "FocusChange",
            WindowManagerEvent::MouseCapture(_, _) => "MouseCapture",
            WindowManagerEvent::Manage(_) => "Manage",
            WindowManagerEvent::Unmanage(_) | Self::UnmanageExplicit(..) => "Unmanage",
            WindowManagerEvent::Raise(_) => "Raise",
            WindowManagerEvent::TitleUpdate(_, _) => "TitleUpdate",
        }
    }

    pub fn winevent(self) -> Option<String> {
        match self {
            WindowManagerEvent::Destroy(event, _)
            | WindowManagerEvent::FocusChange(event, _)
            | WindowManagerEvent::Hide(event, _)
            | WindowManagerEvent::Cloak(event, _)
            | WindowManagerEvent::Minimize(event, _)
            | WindowManagerEvent::Show(event, _)
            | WindowManagerEvent::Uncloak(event, _)
            | WindowManagerEvent::MoveResizeStart(event, _)
            | WindowManagerEvent::MoveResizeEnd(event, _)
            | WindowManagerEvent::MouseCapture(event, _)
            | WindowManagerEvent::TitleUpdate(event, _) => Some(event.to_string()),
            WindowManagerEvent::Manage(_)
            | WindowManagerEvent::Unmanage(_)
            | Self::UnmanageExplicit(..)
            | WindowManagerEvent::ModifierDragEnd(..)
            | WindowManagerEvent::DesktopRevealSettled(_)
            | Self::OverviewDrop(_)
            | WindowManagerEvent::Raise(_) => None,
            Self::TopLevelObservation(event, ..) => Some(event.to_string()),
        }
    }

    pub(crate) fn subscriber_event(self) -> Self {
        match self {
            Self::ModifierDragEnd(window, ..) => Self::MoveResizeEnd(WinEvent::SystemMoveSizeEnd, window),
            Self::OverviewDrop(intent) => Self::MoveResizeEnd(WinEvent::SystemMoveSizeEnd, Window { hwnd: intent.hwnd() }),
            Self::UnmanageExplicit(window, _) => Self::Unmanage(window),
            event => event,
        }
    }

    pub fn from_win_event(winevent: WinEvent, window: Window) -> Option<Self> {
        match winevent {
            WinEvent::ObjectDestroy => Option::from(Self::Destroy(winevent, window)),

            WinEvent::ObjectHide => Option::from(Self::Hide(winevent, window)),
            WinEvent::ObjectCloaked => Option::from(Self::Cloak(winevent, window)),

            WinEvent::SystemMinimizeStart => Option::from(Self::Minimize(winevent, window)),

            WinEvent::ObjectShow | WinEvent::SystemMinimizeEnd => {
                Option::from(Self::Show(winevent, window))
            }

            WinEvent::ObjectUncloaked => Option::from(Self::Uncloak(winevent, window)),

            WinEvent::ObjectFocus | WinEvent::SystemForeground => {
                Option::from(Self::FocusChange(winevent, window))
            }
            WinEvent::SystemMoveSizeStart => Option::from(Self::MoveResizeStart(winevent, window)),
            WinEvent::SystemMoveSizeEnd => Option::from(Self::MoveResizeEnd(winevent, window)),
            WinEvent::SystemCaptureStart | WinEvent::SystemCaptureEnd => {
                Option::from(Self::MouseCapture(winevent, window))
            }
            WinEvent::ObjectNameChange => {
                // Some apps like Firefox don't send ObjectCreate or ObjectShow on launch
                // This spams the message queue, but I don't know what else to do. On launch
                // it only sends the following WinEvents :/
                //
                // [yatta\src\windows_event.rs:110] event = 32780 ObjectNameChange
                // [yatta\src\windows_event.rs:110] event = 32779 ObjectLocationChange

                let object_name_change_on_launch = OBJECT_NAME_CHANGE_ON_LAUNCH.lock();
                let object_name_change_title_ignore_list =
                    OBJECT_NAME_CHANGE_TITLE_IGNORE_LIST.lock();
                let regex_identifiers = REGEX_IDENTIFIERS.lock();

                let title = &window.title().ok()?;
                let exe_name = &window.exe().ok()?;
                let class = &window.class().ok()?;
                let path = &window.path().ok()?;

                let mut should_trigger_show = should_act(
                    title,
                    exe_name,
                    class,
                    path,
                    &object_name_change_on_launch,
                    &regex_identifiers,
                )
                .is_some();

                if should_trigger_show {
                    for r in &*object_name_change_title_ignore_list {
                        if r.is_match(title) {
                            should_trigger_show = false;
                        }
                    }
                }

                // should not trigger show on minimized windows, for example when firefox sends
                // this message due to youtube autoplay changing the window title
                // https://github.com/LGUG2Z/komorebi/issues/941
                if should_trigger_show && !window.is_miminized() {
                    Option::from(Self::Show(winevent, window))
                } else {
                    Option::from(Self::TitleUpdate(winevent, window))
                }
            }
            _ => None,
        }
    }
}
