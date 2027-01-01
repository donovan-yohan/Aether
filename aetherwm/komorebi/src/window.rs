use crate::AnimationStyle;
use crate::FLOATING_APPLICATIONS;
use crate::FLOATING_WINDOW_TOGGLE_ASPECT_RATIO;
use crate::HIDDEN_HWNDS;
use crate::HIDING_BEHAVIOUR;
use crate::IGNORE_IDENTIFIERS;
use crate::LAYERED_WHITELIST;
use crate::MANAGE_IDENTIFIERS;
use crate::NO_TITLEBAR;
use crate::REGEX_IDENTIFIERS;
use crate::SLOW_APPLICATION_COMPENSATION_TIME;
use crate::SLOW_APPLICATION_IDENTIFIERS;
use crate::WSL2_UI_PROCESSES;
use crate::animation::ANIMATION_DURATION_GLOBAL;
use crate::animation::ANIMATION_DURATION_PER_ANIMATION;
use crate::animation::ANIMATION_ENABLED_GLOBAL;
use crate::animation::ANIMATION_ENABLED_PER_ANIMATION;
use crate::animation::ANIMATION_MANAGER;
use crate::animation::ANIMATION_STYLE_GLOBAL;
use crate::animation::ANIMATION_STYLE_PER_ANIMATION;
use crate::animation::AnimationEngine;
use crate::animation::RenderDispatcher;
use crate::animation::lerp::Lerp;
use crate::animation::prefix::AnimationPrefix;
use crate::animation::prefix::new_animation_key;
use crate::border_manager;
use crate::park;
use crate::core::ApplicationIdentifier;
use crate::core::HidingBehaviour;
use crate::core::Rect;
use crate::core::config_generation::IdWithIdentifier;
use crate::core::config_generation::MatchingRule;
use crate::core::config_generation::MatchingStrategy;
use crate::focus_manager;
use crate::stackbar_manager;
use crate::styles::ExtendedWindowStyle;
use crate::styles::WindowStyle;
use crate::transparency_manager;
use crate::window_manager_event::WindowManagerEvent;
use crate::windows_api;
use crate::windows_api::WindowsApi;
use color_eyre::eyre;
use crossbeam_utils::atomic::AtomicConsume;
use regex::Regex;
use serde::Deserialize;
use serde::Serialize;
use serde::Serializer;
use serde::ser::SerializeStruct;
use std::collections::HashMap;
use std::convert::TryFrom;
use std::fmt::Display;
use std::fmt::Formatter;
use std::fmt::Write as _;
use std::sync::atomic::AtomicI32;
use std::sync::atomic::Ordering;
use std::time::Duration;
use strum::Display;
use strum::EnumString;
use windows::Win32::Foundation::HWND;

// A reveal may use a different visibility backend than ordinary workspace
// switches. Keep the inverse with the HWND, even after return intent expires.
// Always acquire this after HIDDEN_HWNDS when mutating visibility.
struct DesktopHide {
    owner: (u32, u32),
    ticket: std::sync::Arc<()>,
    restoring: bool,
}

static DESKTOP_HIDDEN: std::sync::LazyLock<parking_lot::Mutex<HashMap<isize, DesktopHide>>> =
    std::sync::LazyLock::new(|| parking_lot::Mutex::new(HashMap::new()));

// A provisional marker belongs to one entered lane turn, not every repair
// with the same foreground ticket. Always mutate under HIDDEN_HWNDS.
static STALE_HIDE_WRITES: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<isize>>> =
    std::sync::LazyLock::new(Default::default);

// The shell can cloak an entire owner group. Select the existing per-HWND
// park backend for independently managed app tiles on different displays.
#[derive(Clone, Copy)]
struct TilePark {
    native: (u32, u32),
    eligible: bool,
}

static TILE_PARKS: std::sync::LazyLock<parking_lot::Mutex<HashMap<isize, TilePark>>> =
    std::sync::LazyLock::new(|| parking_lot::Mutex::new(HashMap::new()));

pub static MINIMUM_WIDTH: AtomicI32 = AtomicI32::new(0);
pub static MINIMUM_HEIGHT: AtomicI32 = AtomicI32::new(0);

fn permanently_ignored_class(class: &str) -> bool {
    // Input helpers inherit their owner's executable (including Discord's manage
    // override). Tiling them on uncloak makes the reaper undo the layout again.
    matches!(
        class,
        "Chrome_RenderWidgetHostHWND"
            | "Windows.Internal.Shell.TabProxyWindow"
            | "IME"
            | "MSCTFIME UI"
    )
}

#[derive(Debug, Default, Clone, Copy, Deserialize, PartialEq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct Window {
    pub hwnd: isize,
}

impl From<isize> for Window {
    fn from(value: isize) -> Self {
        Self { hwnd: value }
    }
}

impl From<HWND> for Window {
    fn from(value: HWND) -> Self {
        Self {
            hwnd: value.0 as isize,
        }
    }
}

#[allow(clippy::module_name_repetitions)]
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct WindowDetails {
    pub title: String,
    pub exe: String,
    pub class: String,
}

impl TryFrom<Window> for WindowDetails {
    type Error = eyre::ErrReport;

    fn try_from(value: Window) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            title: value.title()?,
            exe: value.exe()?,
            class: value.class()?,
        })
    }
}

impl Display for Window {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let mut display = format!("(hwnd: {}", self.hwnd);

        if let Ok(title) = self.title() {
            write!(display, ", title: {title}")?;
        }

        if let Ok(exe) = self.exe() {
            write!(display, ", exe: {exe}")?;
        }

        if let Ok(class) = self.class() {
            write!(display, ", class: {class}")?;
        }

        write!(display, ")")?;

        write!(f, "{display}")
    }
}

impl Serialize for Window {
    fn serialize<S>(&self, serializer: S) -> eyre::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_struct("Window", 5)?;
        state.serialize_field("hwnd", &self.hwnd)?;
        state.serialize_field(
            "title",
            &self
                .title()
                .unwrap_or_else(|_| String::from("could not get window title")),
        )?;
        state.serialize_field(
            "exe",
            &self
                .exe()
                .unwrap_or_else(|_| String::from("could not get window exe")),
        )?;
        state.serialize_field(
            "class",
            &self
                .class()
                .unwrap_or_else(|_| String::from("could not get window class")),
        )?;
        state.serialize_field(
            "rect",
            &WindowsApi::window_rect(self.hwnd).unwrap_or_default(),
        )?;
        state.end()
    }
}

struct MovementRenderDispatcher {
    hwnd: isize,
    placement: crate::windows_api::WindowPlacementAnimation,
    start_rect: Rect,
    target_rect: Rect,
    top: bool,
    style: AnimationStyle,
    maximize_after: bool,
}

impl MovementRenderDispatcher {
    const PREFIX: AnimationPrefix = AnimationPrefix::Movement;

    pub fn new(
        hwnd: isize,
        start_rect: Rect,
        target_rect: Rect,
        top: bool,
        style: AnimationStyle,
        maximize_after: bool,
    ) -> Self {
        Self {
            hwnd,
            placement: WindowsApi::animate_placement(hwnd),
            start_rect,
            target_rect,
            top,
            style,
            maximize_after,
        }
    }
}

impl RenderDispatcher for MovementRenderDispatcher {
    fn get_animation_key(&self) -> String {
        new_animation_key(MovementRenderDispatcher::PREFIX, self.hwnd.to_string())
    }

    fn pre_render(&self) -> eyre::Result<()> {
        stackbar_manager::STACKBAR_TEMPORARILY_DISABLED.store(true, Ordering::SeqCst);
        stackbar_manager::send_notification();

        Ok(())
    }

    fn render(&self, progress: f64) -> eyre::Result<()> {
        let new_rect = self.start_rect.lerp(self.target_rect, progress, self.style);

        // we don't check WINDOW_HANDLING_BEHAVIOUR here because animations
        // are always run on a separate thread
        // Same call as the final placement in post_render: MoveWindow let apps with a minimum
        // size (e.g. Happ) grow back over their neighbours on every frame and then snap at the
        // end, and it skipped the shadow adjustment so every window jumped by its shadow width
        WindowsApi::place_animation(self.hwnd, &new_rect, false, &self.placement, true)?;
        WindowsApi::invalidate_rect(self.hwnd, None, false);

        Ok(())
    }

    fn post_render(&self) -> eyre::Result<()> {
        // we don't add the async_window_pos flag here because animations
        // are always run on a separate thread
        WindowsApi::finish_movement_placement(
            self.hwnd,
            &self.target_rect,
            self.top,
            &self.placement,
            self.maximize_after,
        )?;
        if ANIMATION_MANAGER
            .lock()
            .count_in_progress(MovementRenderDispatcher::PREFIX)
            == 0
        {
            if WindowsApi::foreground_window().unwrap_or_default() == self.hwnd {
                focus_manager::send_notification(self.hwnd)
            }

            stackbar_manager::STACKBAR_TEMPORARILY_DISABLED.store(false, Ordering::SeqCst);

            stackbar_manager::send_notification();
            transparency_manager::send_notification();
        }

        Ok(())
    }
}

struct TransparencyRenderDispatcher {
    hwnd: isize,
    start_opacity: u8,
    target_opacity: u8,
    style: AnimationStyle,
    is_opaque: bool,
}

impl TransparencyRenderDispatcher {
    const PREFIX: AnimationPrefix = AnimationPrefix::Transparency;

    pub fn new(
        hwnd: isize,
        is_opaque: bool,
        start_opacity: u8,
        target_opacity: u8,
        style: AnimationStyle,
    ) -> Self {
        Self {
            hwnd,
            start_opacity,
            target_opacity,
            style,
            is_opaque,
        }
    }
}

impl RenderDispatcher for TransparencyRenderDispatcher {
    fn get_animation_key(&self) -> String {
        new_animation_key(TransparencyRenderDispatcher::PREFIX, self.hwnd.to_string())
    }

    fn pre_render(&self) -> eyre::Result<()> {
        //transparent
        if !self.is_opaque {
            let window = Window::from(self.hwnd);
            let mut ex_style = window.ex_style()?;
            ex_style.insert(ExtendedWindowStyle::LAYERED);
            window.update_ex_style(&ex_style)?;
        }

        Ok(())
    }

    fn render(&self, progress: f64) -> eyre::Result<()> {
        WindowsApi::set_transparent(
            self.hwnd,
            self.start_opacity
                .lerp(self.target_opacity, progress, self.style),
        )
    }

    fn post_render(&self) -> eyre::Result<()> {
        //opaque
        if self.is_opaque {
            let window = Window::from(self.hwnd);
            let mut ex_style = window.ex_style()?;
            ex_style.remove(ExtendedWindowStyle::LAYERED);
            window.update_ex_style(&ex_style)?;
        }

        Ok(())
    }
}

#[derive(Copy, Clone, Debug, Display, EnumString, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(untagged)]
/// Aspect ratio for temporarily floating windows
pub enum AspectRatio {
    /// Predefined aspect ratio
    #[cfg_attr(feature = "schemars", schemars(title = "Predefined"))]
    Predefined(PredefinedAspectRatio),
    /// Custom W:H aspect ratio
    #[cfg_attr(feature = "schemars", schemars(title = "Custom"))]
    Custom(i32, i32),
}

impl Default for AspectRatio {
    fn default() -> Self {
        AspectRatio::Predefined(PredefinedAspectRatio::default())
    }
}

#[derive(Copy, Clone, Debug, Default, Display, EnumString, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
/// Predefined aspect ratio
pub enum PredefinedAspectRatio {
    /// 21:9
    Ultrawide,
    /// 16:9
    Widescreen,
    /// 4:3
    #[default]
    Standard,
}

impl AspectRatio {
    pub fn width_and_height(self) -> (i32, i32) {
        match self {
            AspectRatio::Predefined(predefined) => match predefined {
                PredefinedAspectRatio::Ultrawide => (21, 9),
                PredefinedAspectRatio::Widescreen => (16, 9),
                PredefinedAspectRatio::Standard => (4, 3),
            },
            AspectRatio::Custom(w, h) => (w, h),
        }
    }
}

impl Window {
    pub const fn hwnd(self) -> HWND {
        HWND(windows_api::as_ptr!(self.hwnd))
    }

    /// Stage *only* normal, unparked geometry. Never unmaximize, unpark or
    /// restore an inactive window just to find out whether it can transfer.
    pub(crate) fn launcher_cross_display(
        self,
        owner: (u32, u32),
        from: &Rect,
        to: &Rect,
        staged_tile: Option<Rect>,
        consent: &dyn Fn() -> bool,
    ) -> eyre::Result<()> {
        let h = self.hwnd;
        if WindowsApi::window_thread_process_id(h) != owner
            || WindowsApi::is_iconic(h)
            || WindowsApi::is_zoomed(h)
            || park::is_parked(h)
            || from.right <= 0
            || from.bottom <= 0
            || to.right <= 0
            || to.bottom <= 0
        {
            eyre::bail!("cannot stage launcher geometry");
        }
        if let Some(rect) = staged_tile {
            if rect.right <= 0
                || rect.bottom <= 0
                || rect.left < to.left
                || rect.top < to.top
                || rect.left.saturating_add(rect.right) > to.left.saturating_add(to.right)
                || rect.top.saturating_add(rect.bottom) > to.top.saturating_add(to.bottom)
            {
                eyre::bail!("launcher tile outside destination work area");
            }
            return WindowsApi::launcher_position(h, owner, &rect, consent);
        }
        let frame = WindowsApi::window_rect(h)?;
        let scaled = |v: i32, a: i32, b: i32| (i64::from(v) * i64::from(b) / i64::from(a)) as i32;
        let w = scaled(frame.right, from.right, to.right).clamp(1, to.right);
        let hgt = scaled(frame.bottom, from.bottom, to.bottom).clamp(1, to.bottom);
        let rect = Rect {
            left: to.left
                + scaled(frame.left.saturating_sub(from.left), from.right, to.right)
                    .clamp(0, to.right - w),
            top: to.top
                + scaled(frame.top.saturating_sub(from.top), from.bottom, to.bottom)
                    .clamp(0, to.bottom - hgt),
            right: w,
            bottom: hgt,
        };
        WindowsApi::launcher_position(h, owner, &rect, consent)
    }

    pub fn move_to_area(&mut self, current_area: &Rect, target_area: &Rect) -> eyre::Result<()> {
        let current_rect = WindowsApi::window_rect(self.hwnd)?;
        let x_diff = target_area.left - current_area.left;
        let y_diff = target_area.top - current_area.top;
        let x_ratio = f32::abs((target_area.right as f32) / (current_area.right as f32));
        let y_ratio = f32::abs((target_area.bottom as f32) / (current_area.bottom as f32));
        let window_relative_x = current_rect.left - current_area.left;
        let window_relative_y = current_rect.top - current_area.top;
        let corrected_relative_x = (window_relative_x as f32 * x_ratio) as i32;
        let corrected_relative_y = (window_relative_y as f32 * y_ratio) as i32;
        let window_x = current_area.left + corrected_relative_x;
        let window_y = current_area.top + corrected_relative_y;
        let left = x_diff + window_x;
        let top = y_diff + window_y;

        let corrected_width = (current_rect.right as f32 * x_ratio) as i32;
        let corrected_height = (current_rect.bottom as f32 * y_ratio) as i32;

        let new_rect = Rect {
            left,
            top,
            right: corrected_width,
            bottom: corrected_height,
        };

        let is_maximized = &new_rect == target_area;
        if is_maximized {
            WindowsApi::unmaximize_window(self.hwnd);
        }
        // Restore maximized state at this transfer's final placement, not from
        // an independent timer watching unrelated animations.
        self.set_position_with_finish(&new_rect, true, is_maximized)
    }

    pub fn center(&mut self, work_area: &Rect, resize: bool) -> eyre::Result<()> {
        self.set_position(&self.center_rect(work_area, resize)?, true)
    }

    pub(crate) fn center_launcher_first(
        &self,
        work_area: &Rect,
        resize: bool,
        owner: (u32, u32),
        current: &dyn Fn() -> bool,
        commit: impl FnOnce(),
    ) -> eyre::Result<()> {
        WindowsApi::launcher_first_center(self.hwnd, owner, current, || self.center_rect(work_area, resize), commit)
    }

    pub fn center_rect(&self, work_area: &Rect, resize: bool) -> eyre::Result<Rect> {
        let (target_width, target_height) = if resize {
            let (aspect_ratio_width, aspect_ratio_height) = FLOATING_WINDOW_TOGGLE_ASPECT_RATIO
                .lock()
                .width_and_height();
            let target_height = work_area.bottom / 2;
            let target_width = (target_height * aspect_ratio_width) / aspect_ratio_height;
            (target_width, target_height)
        } else {
            let current_rect = WindowsApi::window_rect(self.hwnd)?;
            (current_rect.right, current_rect.bottom)
        };

        let x = work_area.left + ((work_area.right - target_width) / 2);
        let y = work_area.top + ((work_area.bottom - target_height) / 2);

        Ok(Rect {
            left: x,
            top: y,
            right: target_width,
            bottom: target_height,
        })
    }

    pub fn set_position(&self, layout: &Rect, top: bool) -> eyre::Result<()> {
        self.set_position_with_finish(layout, top, false)
    }

    fn set_position_with_finish(
        &self,
        layout: &Rect,
        top: bool,
        maximize_after: bool,
    ) -> eyre::Result<()> {
        let window_rect = WindowsApi::window_rect(self.hwnd)?;

        if window_rect.eq(layout) {
            // The matching sample is not authoritative while an old write
            // may still settle. Recheck equality at this command's native turn.
            return if maximize_after {
                WindowsApi::finish_direct_placement(self.hwnd, layout, top, true, true)
            } else {
                WindowsApi::position_window_when_changed(self.hwnd, layout, top)
            };
        }

        let animation_enabled = ANIMATION_ENABLED_PER_ANIMATION.lock();
        let move_enabled = animation_enabled.get(&MovementRenderDispatcher::PREFIX);

        if (move_enabled.is_some_and(|enabled| *enabled)
            || ANIMATION_ENABLED_GLOBAL.load(Ordering::SeqCst))
            && !crate::animation::movement_animations_suppressed()
        {
            let duration = Duration::from_millis(
                *ANIMATION_DURATION_PER_ANIMATION
                    .lock()
                    .get(&MovementRenderDispatcher::PREFIX)
                    .unwrap_or(&ANIMATION_DURATION_GLOBAL.load(Ordering::SeqCst)),
            );
            let style = *ANIMATION_STYLE_PER_ANIMATION
                .lock()
                .get(&MovementRenderDispatcher::PREFIX)
                .unwrap_or(&ANIMATION_STYLE_GLOBAL.lock());

            let render_dispatcher = MovementRenderDispatcher::new(
                self.hwnd,
                window_rect,
                *layout,
                top,
                style,
                maximize_after,
            );

            AnimationEngine::animate(render_dispatcher, duration)
        } else {
            WindowsApi::finish_direct_placement(self.hwnd, layout, top, true, maximize_after)
        }
    }

    pub(crate) fn index_owned_tiles(monitors: &std::collections::VecDeque<crate::monitor::Monitor>) {
        Self::refresh_owned_tiles(monitors, true);
    }

    pub(crate) fn refresh_owned_tiles(
        monitors: &std::collections::VecDeque<crate::monitor::Monitor>,
        routes_changed: bool,
    ) {
        use windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow};

        // known_hwnds conflates tiles with floats/maximized windows, and
        // monitor removal can edit it directly. Compare actual tiled routes
        // before doing any native lookups. Stack and focus order don't matter.
        static DISPLAYS: std::sync::LazyLock<std::sync::Mutex<HashMap<isize, usize>>> =
            std::sync::LazyLock::new(Default::default);
        let tiled = || {
            monitors.iter().enumerate().flat_map(|(display, monitor)| {
                monitor.workspaces().iter().flat_map(move |workspace| {
                    workspace
                        .containers()
                        .iter()
                        .chain(&workspace.monocle_container)
                        .flat_map(|container| container.windows())
                        .map(move |window| (window.hwnd, display))
                })
            })
        };
        if !routes_changed {
            let previous = DISPLAYS.lock().unwrap();
            let mut count = 0;
            if tiled().all(|(hwnd, display)| {
                count += 1;
                previous.get(&hwnd) == Some(&display)
            }) && count == previous.len() {
                return;
            }
        }
        let tiles: HashMap<_, _> = tiled().collect();
        let mut next = HashMap::new();
        for (&child, &display) in &tiles {
            let window = Self::from(child);
            let Ok(owner) = (unsafe { GetWindow(window.hwnd(), GW_OWNER) }) else {
                continue;
            };
            let owner = owner.0 as isize;
            if tiles.get(&owner).is_none_or(|&other| other == display)
                || !window.ex_style().is_ok_and(|s| s.contains(ExtendedWindowStyle::APPWINDOW))
            {
                continue;
            }
            let native = WindowsApi::window_thread_process_id(child);
            if native.0 != 0 && native.1 != 0 && WindowsApi::window_thread_process_id(owner) == native {
                for hwnd in [owner, child] {
                    next.insert(hwnd, TilePark { native, eligible: true });
                }
            }
        }

        // Publish between visibility admissions. Otherwise a peer can disappear
        // between tile selection and the reservation that owns its inverse.
        let _hidden = HIDDEN_HWNDS.lock();
        let mut current = TILE_PARKS.lock();
        for (&hwnd, previous) in current.iter() {
            if !next.contains_key(&hwnd)
                && park::has_park_for_owner(hwnd, previous.native)
                && monitors.iter().flat_map(|m| m.workspaces()).any(|w| w.contains_window(hwnd))
            {
                next.insert(hwnd, TilePark {
                    native: previous.native,
                    eligible: false,
                });
            }
        }
        *current = next;
        *DISPLAYS.lock().unwrap() = tiles;
    }

    pub(crate) fn has_tile_park(self) -> bool {
        let owner = TILE_PARKS.lock().get(&self.hwnd).map(|tile| tile.native);
        owner.is_some_and(|owner| {
            WindowsApi::window_thread_process_id(self.hwnd) == owner
                && park::has_park_for_owner(self.hwnd, owner)
        })
    }

    pub fn is_maximized(self) -> bool {
        WindowsApi::is_zoomed(self.hwnd)
    }

    pub fn is_miminized(self) -> bool {
        WindowsApi::is_iconic(self.hwnd)
    }

    pub fn is_visible(self) -> bool {
        WindowsApi::is_window_visible(self.hwnd)
    }

    pub(crate) fn can_hide_for_desktop(self, monitor: isize) -> bool {
        self.is_visible()
            && !self.is_miminized()
            && !self.is_cloaked().unwrap_or(true)
            && WindowsApi::monitor_from_window(self.hwnd) == monitor
            && !crate::hypr::special::is_special(self.hwnd)
            && !HIDDEN_HWNDS.lock().contains(&self.hwnd)
    }

    pub(crate) fn restore_desktop_orphans(
        managed: &std::collections::HashSet<isize>,
        mut quit: Option<&mut crate::quit::Restores>,
    ) -> std::collections::HashSet<isize> {
        // Membership can be lost independently of visibility custody. Take
        // only ledger keys, then revalidate the owner in restore_visibility.
        let orphans: std::collections::HashSet<_> = DESKTOP_HIDDEN
            .lock()
            .keys()
            .copied()
            .filter(|hwnd| !managed.contains(hwnd))
            .collect();
        for &hwnd in &orphans {
            Self::from(hwnd).restore_visibility(quit.is_some(), false, quit.as_deref_mut(), true, None);
        }
        orphans
    }

    // Quit is still holding ingress closed. Release a successful inverse, or
    // compensate its own show without converting it to an ordinary hide.
    pub(crate) fn settle_quit_show(
        self,
        shown: bool,
        keep_hidden: bool,
        rollback: &mut crate::quit::Restores,
    ) {
        use crate::desktop_settlement::Visibility;
        let hwnd = self.hwnd;
        let hidden = HIDDEN_HWNDS.lock();
        let mut hides = DESKTOP_HIDDEN.lock();
        let Some(hide) = hides.get_mut(&hwnd) else { return; };
        let owner = hide.owner;
        let ticket = hide.ticket.clone();
        let owner_retired = WindowsApi::window_thread_process_id(hwnd) != owner;
        if !keep_hidden || owner_retired {
            drop(hides);
            drop(hidden);
            if owner_retired {
                Self::settle_desktop_visibility(hwnd, &ticket, true, Visibility::OwnerRetired);
            } else if shown {
                Self::settle_desktop_visibility(hwnd, &ticket, true, Visibility::Applied);
            }
            return;
        }
        hide.restoring = false;
        if !self.is_visible() {
            return; // failed show left the existing inverse intact
        }
        let done = rollback.track_desktop(hwnd);
        let run = WindowsApi::reserve_desktop_visibility(hwnd, owner, false, false, None, None, move |result| {
            Self::settle_desktop_visibility(hwnd, &ticket, false, result);
            let _ = done.send(result);
        });
        drop(hides);
        drop(hidden);
        run();
        border_manager::hide_border(hwnd);
    }

    fn desktop_hide_for_reassert(self) -> Option<((u32, u32), std::sync::Arc<()>)> {
        DESKTOP_HIDDEN.lock().get(&self.hwnd).and_then(|hide| {
            (!hide.restoring && hide.owner == WindowsApi::window_thread_process_id(self.hwnd))
                .then(|| (hide.owner, hide.ticket.clone()))
        })
    }

    pub(crate) fn has_desktop_visibility(self) -> bool {
        DESKTOP_HIDDEN.lock().get(&self.hwnd).is_some_and(|hide| {
            hide.owner == WindowsApi::window_thread_process_id(self.hwnd)
        })
    }

    pub(crate) fn forget_desktop_hide(self) {
        // Destroy can arrive after HWND reuse; the fresh owner must not lose an active hide.
        if !self.is_window() {
            let mut hidden = HIDDEN_HWNDS.lock();
            if DESKTOP_HIDDEN.lock().remove(&self.hwnd).is_some() {
                hidden.retain(|hwnd| *hwnd != self.hwnd);
            }
        }
    }

    pub(crate) fn hide_for_desktop(
        self,
        visit: Option<std::num::NonZeroU64>,
        turn: Option<crate::desktop_settlement::Turn>,
    ) {
        use crate::desktop_settlement::Visibility;
        let owner = WindowsApi::window_thread_process_id(self.hwnd);
        let mut hidden = HIDDEN_HWNDS.lock();
        if owner.0 == 0 || hidden.contains(&self.hwnd) || crate::quit::final_visibility() {
            drop(hidden);
            if let Some(turn) = turn {
                turn.finish(if owner.0 == 0 { Visibility::OwnerRetired } else { Visibility::Failed });
            }
            return;
        }
        let hwnd = self.hwnd;
        let ticket = std::sync::Arc::new(());
        DESKTOP_HIDDEN.lock().insert(hwnd, DesktopHide {
            owner,
            ticket: ticket.clone(),
            restoring: false,
        });
        hidden.push(hwnd);
        let run = WindowsApi::reserve_desktop_visibility(hwnd, owner, false, false, visit, turn, move |outcome| {
            Self::settle_desktop_visibility(hwnd, &ticket, false, outcome);
        });
        drop(hidden);
        run();
        border_manager::hide_border(self.hwnd);
    }

    fn settle_desktop_visibility(
        hwnd: isize,
        ticket: &std::sync::Arc<()>,
        show: bool,
        result: crate::desktop_settlement::Visibility,
    ) {
        use crate::desktop_settlement::Visibility;
        let mut hidden = HIDDEN_HWNDS.lock();
        let mut hides = DESKTOP_HIDDEN.lock();
        if let Some(hide) = hides.get_mut(&hwnd)
            && std::sync::Arc::ptr_eq(&hide.ticket, ticket)
        {
            if result == Visibility::OwnerRetired || (show && result == Visibility::Applied) {
                hides.remove(&hwnd);
                hidden.retain(|entry| *entry != hwnd);
            } else if show {
                // Same owner, failed native show: let an explicit later route
                // or shutdown try the retained inverse, not a foreign HWND.
                hide.restoring = false;
            }
        }
    }

    pub(crate) fn release_desktop_unmanaged(self, owner: (u32, u32)) {
        self.restore_visibility_for_owner(false, false, None, true, None, Some(owner));
    }

    pub(crate) fn restore_for_desktop(self, turn: Option<crate::desktop_settlement::Turn>) {
        self.restore_visibility(true, false, None, true, turn);
    }

    pub fn hide_with_border(self, hide_border: bool) {
        self.hide_with_mode(hide_border, true);
    }

    pub(crate) fn hide_with_mode(self, hide_border: bool, inline: bool) {
        self.hide_with_owner(hide_border, inline, None);
    }

    pub(crate) fn hide_stale_show(self, owner: (u32, u32)) {
        // Keep the backend and restore custody, but do not inline a native
        // repair under the WM lock or resample a replacement HWND.
        self.hide_with_owner(true, false, Some(owner));
    }

    // Only a stale repair that enters its actual native write can publish a
    // provisional marker (native Hide/Minimize may arrive before the call returns).
    // Superseding model visibility revokes the ticket under the same hide lock.
    pub(crate) fn begin_stale_hide_marker(
        hwnd: isize, owner: (u32, u32), ticket: &std::sync::atomic::AtomicBool,
    ) -> Option<bool> {
        let mut hidden = HIDDEN_HWNDS.lock();
        if !ticket.load(Ordering::Acquire) || WindowsApi::window_thread_process_id(hwnd) != owner {
            return None;
        }
        // An earlier failed desktop show still owns the inverse. Do not
        // replace it with a different native backend after a failed return.
        let mut desktop = DESKTOP_HIDDEN.lock();
        if let Some(hide) = desktop.get(&hwnd) {
            if hide.owner == owner { return None; }
            desktop.remove(&hwnd);
            hidden.retain(|&entry| entry != hwnd);
        }
        let inserted = !hidden.contains(&hwnd);
        if inserted {
            hidden.push(hwnd);
            STALE_HIDE_WRITES.lock().unwrap().insert(hwnd);
        }
        Some(inserted)
    }

    pub(crate) fn finish_stale_hide_marker(
        hwnd: isize, owner: (u32, u32), inserted: bool, applied: bool,
    ) {
        if !inserted { return; }
        let mut hidden = HIDDEN_HWNDS.lock();
        if STALE_HIDE_WRITES.lock().unwrap().remove(&hwnd)
            && (!applied || WindowsApi::window_thread_process_id(hwnd) != owner)
        {
            hidden.retain(|&entry| entry != hwnd);
        }
    }

    fn hide_with_owner(self, hide_border: bool, inline: bool, expected: Option<(u32, u32)>) {
        use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_MINIMIZE};
        let mut programmatically_hidden_hwnds = HIDDEN_HWNDS.lock();
        if crate::quit::final_visibility()
            || expected
                .is_some_and(|owner| WindowsApi::window_thread_process_id(self.hwnd) != owner)
        {
            return;
        }
        if expected.is_none() {
            STALE_HIDE_WRITES.lock().unwrap().remove(&self.hwnd);
            crate::desktop_reveal::cancel_stale_repairs(self.hwnd, WindowsApi::window_thread_process_id(self.hwnd));
        }
        if let Some((owner, ticket)) = self.desktop_hide_for_reassert() {
            if expected.is_some_and(|expected| expected != owner) {
                return;
            }
            // Re-hiding an inactive workspace must not turn this hide into a park or minimize.
            let run = WindowsApi::reserve_desktop_visibility_guarded(
                self.hwnd,
                owner,
                false,
                inline,
                None,
                None,
                expected.is_some(),
                move |outcome| {
                    Self::settle_desktop_visibility(self.hwnd, &ticket, false, outcome);
                },
            );
            drop(programmatically_hidden_hwnds);
            run();
            if hide_border {
                border_manager::hide_border(self.hwnd);
            }
            return;
        }
        // An already-admitted show is ahead of the ordinary hide below. This
        // new backend owns the subsequent restore, not the retiring reveal.
        let already_hidden = programmatically_hidden_hwnds.contains(&self.hwnd);
        if expected.is_none() {
            DESKTOP_HIDDEN.lock().remove(&self.hwnd);
            if !already_hidden {
                programmatically_hidden_hwnds.push(self.hwnd);
            }
        }

        let hiding_behaviour = *HIDING_BEHAVIOUR.lock();
        #[allow(deprecated)]
        let run: Box<dyn FnOnce()> = match hiding_behaviour {
            HidingBehaviour::Hide => Box::new(WindowsApi::reserve_show_window_owned(
                self.hwnd, expected, SW_HIDE, inline,
            )),
            HidingBehaviour::Minimize => Box::new(WindowsApi::reserve_show_window_owned(
                self.hwnd,
                expected,
                SW_MINIMIZE,
                inline,
            )),
            HidingBehaviour::Cloak if crate::com::cloak_available() => {
                if let Some(owner) = self.tile_park_owner(already_hidden) {
                    if expected.is_some_and(|expected| expected != owner) {
                        return;
                    }
                    let Some(run) = park::reserve_park_for_current(
                        self.hwnd,
                        Some(owner),
                        inline,
                        expected.is_some(),
                    ) else {
                        if !already_hidden && expected.is_none() {
                            programmatically_hidden_hwnds.retain(|&hwnd| hwnd != self.hwnd);
                        }
                        return;
                    };
                    Box::new(run)
                } else {
                    if expected.is_none() {
                        park::retire_replaced_park(self.hwnd);
                    }
                    Box::new(WindowsApi::reserve_cloak_window_owned(self.hwnd, expected, 2, inline))
                }
            }
            HidingBehaviour::Cloak => {
                Box::new(park::reserve_park_owned(self.hwnd, expected, inline))
            }
        };
        drop(programmatically_hidden_hwnds);
        run();
        if hide_border {
            border_manager::hide_border(self.hwnd);
        }
    }

    fn tile_park_owner(self, already_hidden: bool) -> Option<(u32, u32)> {
        let tile = TILE_PARKS.lock().get(&self.hwnd).copied()?;
        if WindowsApi::window_thread_process_id(self.hwnd) != tile.native {
            return None;
        }
        // Park admission, native completion and recovery belong to one ledger.
        // A re-hide can arrive after logical unpark but before native return.
        if park::has_park_for_owner(self.hwnd, tile.native) {
            return Some(tile.native);
        }
        (tile.eligible
            && !already_hidden
            && self.is_visible()
            && !self.is_miminized()
            && !self.is_cloaked().unwrap_or(true))
            .then_some(tile.native)
    }

    pub fn hide(self) {
        self.hide_with_border(true);
    }

    pub fn restore_with_border(self, restore_border: bool) {
        self.restore_with_mode(restore_border, true);
    }

    pub(crate) fn restore_with_mode(self, restore_border: bool, inline: bool) {
        self.restore_visibility(restore_border, inline, None, false, None);
    }

    pub(crate) fn visible_workspace_owner(self) -> Option<(u32, u32)> {
        if !self.is_window() {
            return None;
        }
        let owner = WindowsApi::window_thread_process_id(self.hwnd);
        (owner.0 != 0
            && owner.1 != 0
            && self.is_visible()
            && !self.is_miminized()
            && !self.is_cloaked().unwrap_or(true)
            && !HIDDEN_HWNDS.lock().contains(&self.hwnd)
            && WindowsApi::window_thread_process_id(self.hwnd) == owner)
            .then_some(owner)
    }

    pub(crate) fn launcher_owns_hidden_window(self, owner: (u32, u32)) -> bool {
        HIDDEN_HWNDS.lock().contains(&self.hwnd) && !DESKTOP_HIDDEN.lock().contains_key(&self.hwnd)
            && WindowsApi::window_thread_process_id(self.hwnd) == owner
    }

    pub(crate) fn restore_for_workspace_owner(self, owner: (u32, u32)) {
        // The asynchronous border lookup does not carry this HWND's original owner.
        self.restore_visibility_for_owner(false, true, None, false, None, Some(owner));
    }

    pub(crate) fn restore_for_quit(self, restores: &mut crate::quit::Restores) {
        self.restore_visibility(true, false, Some(restores), false, None);
    }

    fn restore_visibility(
        self,
        restore_border: bool,
        inline: bool,
        quit: Option<&mut crate::quit::Restores>,
        desktop_only: bool,
        turn: Option<crate::desktop_settlement::Turn>,
    ) {
        self.restore_visibility_for_owner(restore_border, inline, quit, desktop_only, turn, None);
    }

    fn restore_visibility_for_owner(
        self,
        restore_border: bool,
        inline: bool,
        mut quit: Option<&mut crate::quit::Restores>,
        desktop_only: bool,
        mut turn: Option<crate::desktop_settlement::Turn>,
        expected_owner: Option<(u32, u32)>,
    ) {
        use crate::desktop_settlement::Visibility;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
        let mut programmatically_hidden_hwnds = HIDDEN_HWNDS.lock();
        if quit.is_none() && crate::quit::final_visibility() {
            drop(programmatically_hidden_hwnds);
            if let Some(turn) = turn { turn.finish(Visibility::Failed); }
            return;
        }
        let hwnd = self.hwnd;
        // Only invert the ordinary hide of an originally visible, matching owner.
        if expected_owner.is_some_and(|expected| {
            expected.0 == 0
                || expected.1 == 0
                || WindowsApi::window_thread_process_id(hwnd) != expected
                || (!desktop_only && !programmatically_hidden_hwnds.contains(&hwnd))
        }) {
            return;
        }
        let ticket = {
            let mut hides = DESKTOP_HIDDEN.lock();
            if let Some(hide) = hides.get_mut(&hwnd) {
                // A workspace rollback cannot consume this separate reveal
                // ticket; explicit detach may release only the exact owner.
                if expected_owner.is_some_and(|owner| !desktop_only || hide.owner != owner) {
                    return;
                }
                if hide.owner == WindowsApi::window_thread_process_id(hwnd) {
                    if quit.is_some() {
                        // A previously admitted show must not retire the inverse
                        // now owned by the final visibility transaction.
                        hide.ticket = std::sync::Arc::new(());
                    }
                    hide.restoring = true;
                    Some((hide.owner, std::sync::Arc::clone(&hide.ticket)))
                } else {
                    hides.remove(&hwnd);
                    programmatically_hidden_hwnds.retain(|entry| *entry != hwnd);
                    drop(hides);
                    drop(programmatically_hidden_hwnds);
                    if let Some(quit) = quit { quit.retire_desktop(hwnd); }
                    if let Some(turn) = turn { turn.finish(Visibility::OwnerRetired); }
                    return;
                }
            } else {
                None
            }
        };
        if desktop_only && ticket.is_none() {
            drop(programmatically_hidden_hwnds);
            if let Some(turn) = turn { turn.finish(Visibility::OwnerRetired); }
            return;
        }
        if ticket.is_none() && expected_owner.is_none() {
            programmatically_hidden_hwnds.retain(|entry| *entry != hwnd);
        }

        let hiding_behaviour = *HIDING_BEHAVIOUR.lock();
        #[allow(deprecated)]
        let run: Option<Box<dyn FnOnce()>> = match (ticket, hiding_behaviour) {
            (Some((owner, ticket)), _) => {
                let done = quit.take().map(|quit| quit.track_desktop(hwnd));
                Some(Box::new(WindowsApi::reserve_desktop_visibility(hwnd, owner, true, inline, None, turn.take(), move |result| {
                    // Keep successful quit shows until the whole desktop phase
                    // commits; mixed results may need this exact inverse back.
                    if done.is_none() || result != Visibility::Applied {
                        Self::settle_desktop_visibility(hwnd, &ticket, true, result);
                    }
                    if let Some(done) = done { let _ = done.send(result); }
                })))
            }
            (None, HidingBehaviour::Hide | HidingBehaviour::Minimize) => {
                Some(Box::new(WindowsApi::reserve_show_window_for_owner(
                    self.hwnd,
                    SW_SHOWNOACTIVATE,
                    inline,
                    expected_owner,
                )))
            }
            (None, HidingBehaviour::Cloak) => {
                // An existing park takes precedence over Explorer visibility.
                match park::reserve_unpark_for_owner(hwnd, inline, expected_owner) {
                    Ok(Some(run)) => Some(Box::new(run)),
                    Ok(None) if crate::com::cloak_available() => Some(Box::new(
                        WindowsApi::reserve_cloak_window_for_owner(hwnd, 0, inline, expected_owner),
                    )),
                    Ok(None) => None,
                    Err(()) => return,
                }
            }
        };
        if expected_owner.is_some() && !desktop_only && run.is_some() {
            programmatically_hidden_hwnds.retain(|&entry| entry != hwnd);
        }
        if expected_owner.is_none() || run.is_some() {
            STALE_HIDE_WRITES.lock().unwrap().remove(&hwnd);
            let owner = expected_owner.unwrap_or_else(|| WindowsApi::window_thread_process_id(hwnd));
            crate::desktop_reveal::cancel_stale_repairs(hwnd, owner);
        }
        // Reserve visibility and its marker under the hide ledger, but don't
        // enter Win32 or await an older turn while the ledger is held.
        if let (Some(_), Some(restores)) = (&run, quit) {
            restores.track(self.hwnd);
        }
        drop(programmatically_hidden_hwnds);
        if let Some(run) = run {
            run();
        }
        if restore_border {
            border_manager::show_border(self.hwnd);
        }
    }

    pub fn restore(self) {
        self.restore_with_border(true);
    }

    pub fn minimize(self) {
        let exe = self.exe().unwrap_or_default();
        if !exe.contains("komorebi-bar") {
            WindowsApi::minimize_window(self.hwnd);
        }
    }

    pub fn close(self) -> eyre::Result<()> {
        self.close_with_unmanage(|window| {
            let _ = crate::winevent_listener::event_tx()
                .send(crate::window_manager_event::WindowManagerEvent::Unmanage(window));
            Ok(())
        })
    }

    pub(crate) fn close_with_unmanage(
        self,
        unmanage: impl FnOnce(Self) -> eyre::Result<()>,
    ) -> eyre::Result<()> {
        // Aether: its last picture shrinks away (Hyprland's windowsOut) while the rest take its space
        crate::animation::workspace::window_closing(self.hwnd);
        let animated = crate::animation::workspace::is_closing(self.hwnd);
        WindowsApi::close_window(self.hwnd)?;
        if animated {
            // Aether: out of the layout right away, so the neighbours stretch over its shrinking picture now, not
            // whenever a slow app (browsers take ~0.5 s) gets round to destroying it. An app that does not close
            // after all (an "unsaved changes?" box) is tiled again.
            let result = unmanage(self);
            let hwnd = self.hwnd;
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                if WindowsApi::is_window(hwnd) && WindowsApi::is_window_visible(hwnd) && !WindowsApi::is_iconic(hwnd) {
                    let _ = crate::winevent_listener::event_tx()
                        .send(crate::window_manager_event::WindowManagerEvent::Manage(Window::from(hwnd)));
                }
            });
            result?;
        }
        Ok(())
    }

    pub fn maximize(self) {
        let mut programmatically_hidden_hwnds = HIDDEN_HWNDS.lock();
        STALE_HIDE_WRITES.lock().unwrap().remove(&self.hwnd);
        crate::desktop_reveal::cancel_stale_repairs(self.hwnd, WindowsApi::window_thread_process_id(self.hwnd));
        if let Some(idx) = programmatically_hidden_hwnds
            .iter()
            .position(|&hwnd| hwnd == self.hwnd)
        {
            programmatically_hidden_hwnds.remove(idx);
        }

        WindowsApi::maximize_window(self.hwnd);
    }

    pub fn unmaximize(self) {
        let mut programmatically_hidden_hwnds = HIDDEN_HWNDS.lock();
        STALE_HIDE_WRITES.lock().unwrap().remove(&self.hwnd);
        crate::desktop_reveal::cancel_stale_repairs(self.hwnd, WindowsApi::window_thread_process_id(self.hwnd));
        if let Some(idx) = programmatically_hidden_hwnds
            .iter()
            .position(|&hwnd| hwnd == self.hwnd)
        {
            programmatically_hidden_hwnds.remove(idx);
        }

        WindowsApi::unmaximize_window(self.hwnd);
    }

    pub fn focus(self, mouse_follows_focus: bool) -> eyre::Result<()> {
        let mouse_follows_focus = mouse_follows_focus && crate::window_manager::may_warp_cursor();

        // If the target window is already focused, do nothing.
        if let Ok(ihwnd) = WindowsApi::foreground_window()
            && ihwnd == self.hwnd
        {
            // Center cursor in Window
            if mouse_follows_focus {
                WindowsApi::center_cursor_in_rect(&WindowsApi::window_rect(self.hwnd)?)?;
            }

            return Ok(());
        }

        WindowsApi::raise_and_focus_window(self.hwnd)?;

        // Center cursor in Window
        if mouse_follows_focus {
            WindowsApi::center_cursor_in_rect(&WindowsApi::window_rect(self.hwnd)?)?;
        }

        Ok(())
    }

    pub fn is_focused(self) -> bool {
        WindowsApi::foreground_window().unwrap_or_default() == self.hwnd
    }

    pub fn transparent(self) -> eyre::Result<()> {
        let animation_enabled = ANIMATION_ENABLED_PER_ANIMATION.lock();
        let transparent_enabled = animation_enabled.get(&TransparencyRenderDispatcher::PREFIX);

        if transparent_enabled.is_some_and(|enabled| *enabled)
            || ANIMATION_ENABLED_GLOBAL.load(Ordering::SeqCst)
        {
            let duration = Duration::from_millis(
                *ANIMATION_DURATION_PER_ANIMATION
                    .lock()
                    .get(&TransparencyRenderDispatcher::PREFIX)
                    .unwrap_or(&ANIMATION_DURATION_GLOBAL.load(Ordering::SeqCst)),
            );
            let style = *ANIMATION_STYLE_PER_ANIMATION
                .lock()
                .get(&TransparencyRenderDispatcher::PREFIX)
                .unwrap_or(&ANIMATION_STYLE_GLOBAL.lock());

            let render_dispatcher = TransparencyRenderDispatcher::new(
                self.hwnd,
                false,
                WindowsApi::get_transparent(self.hwnd).unwrap_or(255),
                transparency_manager::TRANSPARENCY_ALPHA.load_consume(),
                style,
            );

            AnimationEngine::animate(render_dispatcher, duration)
        } else {
            let mut ex_style = self.ex_style()?;
            ex_style.insert(ExtendedWindowStyle::LAYERED);
            self.update_ex_style(&ex_style)?;
            WindowsApi::set_transparent(
                self.hwnd,
                transparency_manager::TRANSPARENCY_ALPHA.load_consume(),
            )
        }
    }

    pub fn opaque(self) -> eyre::Result<()> {
        let animation_enabled = ANIMATION_ENABLED_PER_ANIMATION.lock();
        let transparent_enabled = animation_enabled.get(&TransparencyRenderDispatcher::PREFIX);

        if transparent_enabled.is_some_and(|enabled| *enabled)
            || ANIMATION_ENABLED_GLOBAL.load(Ordering::SeqCst)
        {
            let duration = Duration::from_millis(
                *ANIMATION_DURATION_PER_ANIMATION
                    .lock()
                    .get(&TransparencyRenderDispatcher::PREFIX)
                    .unwrap_or(&ANIMATION_DURATION_GLOBAL.load(Ordering::SeqCst)),
            );
            let style = *ANIMATION_STYLE_PER_ANIMATION
                .lock()
                .get(&TransparencyRenderDispatcher::PREFIX)
                .unwrap_or(&ANIMATION_STYLE_GLOBAL.lock());

            let render_dispatcher = TransparencyRenderDispatcher::new(
                self.hwnd,
                true,
                WindowsApi::get_transparent(self.hwnd)
                    .unwrap_or(transparency_manager::TRANSPARENCY_ALPHA.load_consume()),
                255,
                style,
            );

            AnimationEngine::animate(render_dispatcher, duration)
        } else {
            let mut ex_style = self.ex_style()?;
            ex_style.remove(ExtendedWindowStyle::LAYERED);
            self.update_ex_style(&ex_style)
        }
    }

    pub fn set_accent(self, colour: u32) -> eyre::Result<()> {
        WindowsApi::set_window_accent(self.hwnd, Some(colour))
    }

    pub fn remove_accent(self) -> eyre::Result<()> {
        WindowsApi::set_window_accent(self.hwnd, None)
    }

    #[cfg(target_pointer_width = "64")]
    pub fn update_style(self, style: &WindowStyle) -> eyre::Result<()> {
        WindowsApi::update_style(self.hwnd, isize::try_from(style.bits())?)
    }

    #[cfg(target_pointer_width = "32")]
    pub fn update_style(self, style: &WindowStyle) -> eyre::Result<()> {
        WindowsApi::update_style(self.hwnd, i32::try_from(style.bits())?)
    }

    #[cfg(target_pointer_width = "64")]
    pub fn update_ex_style(self, style: &ExtendedWindowStyle) -> eyre::Result<()> {
        WindowsApi::update_ex_style(self.hwnd, isize::try_from(style.bits())?)
    }

    #[cfg(target_pointer_width = "32")]
    pub fn update_ex_style(self, style: &ExtendedWindowStyle) -> eyre::Result<()> {
        WindowsApi::update_ex_style(self.hwnd, i32::try_from(style.bits())?)
    }

    pub fn style(self) -> eyre::Result<WindowStyle> {
        let bits = u32::try_from(WindowsApi::gwl_style(self.hwnd)?)?;
        Ok(WindowStyle::from_bits_truncate(bits))
    }

    pub fn ex_style(self) -> eyre::Result<ExtendedWindowStyle> {
        let bits = u32::try_from(WindowsApi::gwl_ex_style(self.hwnd)?)?;
        Ok(ExtendedWindowStyle::from_bits_truncate(bits))
    }

    pub fn title(self) -> eyre::Result<String> {
        WindowsApi::window_text_w(self.hwnd)
    }

    pub fn path(self) -> eyre::Result<String> {
        let (process_id, _) = WindowsApi::window_thread_process_id(self.hwnd);
        let handle = WindowsApi::process_handle(process_id)?;
        let path = WindowsApi::exe_path(handle);
        WindowsApi::close_process(handle)?;
        path
    }

    /// Whether this window matches a `close_at_app_start_rules` rule and its process has only
    /// just started, so that it opened itself rather than being opened by the user
    pub fn closes_at_app_start(self) -> bool {
        const APP_START: std::time::Duration = std::time::Duration::from_secs(40);

        let rules = crate::CLOSE_AT_APP_START_IDENTIFIERS.lock();
        if rules.is_empty() {
            return false;
        }

        let (Ok(title), Ok(exe), Ok(class), Ok(path)) =
            (self.title(), self.exe(), self.class(), self.path())
        else {
            return false;
        };

        let regex_identifiers = REGEX_IDENTIFIERS.lock();
        if should_act(&title, &exe, &class, &path, &rules, &regex_identifiers).is_none() {
            return false;
        }

        WindowsApi::process_age(self.process_id()).is_some_and(|age| age < APP_START)
    }

    pub fn exe(self) -> eyre::Result<String> {
        let (process_id, _) = WindowsApi::window_thread_process_id(self.hwnd);
        let handle = WindowsApi::process_handle(process_id)?;
        let exe = WindowsApi::exe(handle);
        WindowsApi::close_process(handle)?;
        exe
    }

    pub fn process_id(self) -> u32 {
        let (process_id, _) = WindowsApi::window_thread_process_id(self.hwnd);
        process_id
    }

    pub fn class(self) -> eyre::Result<String> {
        WindowsApi::real_window_class_w(self.hwnd)
    }

    pub(crate) fn can_restore_from_state(self) -> bool {
        // Saved workspaces include legitimately cloaked windows. Only apply the
        // permanent exclusions here, not the visibility checks in should_manage.
        self.exe().is_ok()
            && !self
                .class()
                .is_ok_and(|class| permanently_ignored_class(&class))
    }

    pub fn is_cloaked(self) -> eyre::Result<bool> {
        WindowsApi::is_window_cloaked(self.hwnd)
    }

    pub fn is_window(self) -> bool {
        WindowsApi::is_window(self.hwnd)
    }

    pub fn remove_title_bar(self) -> eyre::Result<()> {
        let mut style = self.style()?;
        style.remove(WindowStyle::CAPTION);
        style.remove(WindowStyle::THICKFRAME);
        self.update_style(&style)
    }

    pub fn add_title_bar(self) -> eyre::Result<()> {
        let mut style = self.style()?;
        style.insert(WindowStyle::CAPTION);
        style.insert(WindowStyle::THICKFRAME);
        self.update_style(&style)
    }

    /// Raise the window to the top of the Z order, but do not activate or focus
    /// it. Use raise_and_focus_window to activate and focus a window.
    /// It also checks if there is a border attached to this window and if it is
    /// it raises it as well.
    pub fn raise(self) -> eyre::Result<()> {
        WindowsApi::raise_window(self.hwnd)?;
        if let Some(border_info) = crate::border_manager::window_border(self.hwnd) {
            WindowsApi::raise_window(border_info.border_hwnd)?;
        }
        Ok(())
    }

    /// Lower the window to the bottom of the Z order, but do not activate or focus
    /// it.
    /// It also checks if there is a border attached to this window and if it is
    /// it lowers it as well.
    pub fn lower(self) -> eyre::Result<()> {
        WindowsApi::lower_window(self.hwnd)?;
        if let Some(border_info) = crate::border_manager::window_border(self.hwnd) {
            WindowsApi::lower_window(border_info.border_hwnd)?;
        }
        Ok(())
    }

    #[tracing::instrument(fields(exe, title), skip(debug))]
    pub fn should_manage(
        self,
        event: Option<WindowManagerEvent>,
        debug: &mut RuleDebug,
    ) -> eyre::Result<bool> {
        if !self.is_window() {
            return Ok(false);
        }

        // Invisible helpers can emit title and uncloak events. Mark them before
        // transient checks can schedule a retry or an app override can admit them.
        debug.is_window = true;
        let Ok(class) = self.class() else {
            return Ok(false);
        };
        if permanently_ignored_class(&class) {
            debug.class = Some(class.clone());
            debug.matches_permaignore_class = Some(class);
            return Ok(false);
        }

        // Hyprland: a window parked in a special workspace (scratchpad) is not tiled while it is there
        if crate::hypr::special::is_special(self.hwnd) || crate::hypr::actions::is_parked(self.hwnd) {
            return Ok(false);
        }

        // Aether: never tile a game or a popup - a borderless window covering its whole monitor (a fullscreen game,
        // left exactly as it is), a no-activate window (notification toasts) or Steam's friends/chat toasts
        if crate::hypr::leave_alone(self.hwnd) {
            return Ok(false);
        }

        // Aether: games are never tiled. A game often opens with a title bar for a moment before it goes fullscreen;
        // tiling it then shrinks it, and games like Overwatch save that as "windowed" for every later launch.
        if let Ok(path) = self.path()
            && crate::hypr::is_game(&class, &path)
        {
            return Ok(false);
        }

        // Aether: splash screens (any app's) are never tiled - before every rule, even a forced "manage"
        if crate::hypr::is_splash(self.hwnd) {
            return Ok(false);
        }

        let rect = WindowsApi::window_rect(self.hwnd).unwrap_or_default();

        if rect.right < MINIMUM_WIDTH.load(Ordering::SeqCst) {
            return Ok(false);
        }

        debug.has_minimum_width = true;

        if rect.bottom < MINIMUM_HEIGHT.load(Ordering::SeqCst) {
            return Ok(false);
        }

        debug.has_minimum_height = true;

        if self.title().is_err() {
            return Ok(false);
        }

        debug.has_title = true;

        let is_cloaked = self.is_cloaked().unwrap_or_default();

        debug.is_cloaked = is_cloaked;

        let mut allow_cloaked = false;

        if let Some(event) = event
            && matches!(
                event,
                WindowManagerEvent::Hide(_, _) | WindowManagerEvent::Cloak(_, _)
            )
        {
            allow_cloaked = true;
        }

        debug.allow_cloaked = allow_cloaked;

        match (allow_cloaked, is_cloaked) {
            // If allowing cloaked windows, we don't need to check the cloaked status
            (true, _) |
            // If not allowing cloaked windows, we need to ensure the window is not cloaked
            (false, false) => {
                if let (Ok(title), Ok(exe_name), Ok(path)) = (self.title(), self.exe(), self.path()) {
                    debug.title = Some(title.clone());
                    debug.exe_name = Some(exe_name.clone());
                    debug.class = Some(class.clone());
                    debug.path = Some(path.clone());
                    // calls for styles can fail quite often for events with windows that aren't really "windows"
                    // since we have moved up calls of should_manage to the beginning of the process_event handler,
                    // we should handle failures here gracefully to be able to continue the execution of process_event
                    if let (Ok(style), Ok(ex_style)) = (&self.style(), &self.ex_style()) {
                        debug.window_style = Some(*style);
                        debug.extended_window_style = Some(*ex_style);
                        let eligible = window_is_eligible(self.hwnd, &title, &exe_name, &class, &path, style, ex_style, event, debug);
                        debug.should_manage = eligible;
                        return Ok(eligible);
                    }
                }
            }
            _ => {}
        }

        Ok(false)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RuleDebug {
    pub should_manage: bool,
    pub is_window: bool,
    pub has_minimum_width: bool,
    pub has_minimum_height: bool,
    pub has_title: bool,
    pub is_cloaked: bool,
    pub allow_cloaked: bool,
    pub allow_layered_transparency: bool,
    pub window_style: Option<WindowStyle>,
    pub extended_window_style: Option<ExtendedWindowStyle>,
    pub title: Option<String>,
    pub exe_name: Option<String>,
    pub class: Option<String>,
    pub path: Option<String>,
    pub matches_permaignore_class: Option<String>,
    pub matches_ignore_identifier: Option<MatchingRule>,
    pub matches_managed_override: Option<MatchingRule>,
    pub matches_layered_whitelist: Option<MatchingRule>,
    pub matches_floating_applications: Option<MatchingRule>,
    pub matches_wsl2_gui: Option<String>,
    pub matches_no_titlebar: Option<MatchingRule>,
}

#[allow(clippy::too_many_arguments)]
fn window_is_eligible(
    hwnd: isize,
    title: &String,
    exe_name: &String,
    class: &String,
    path: &str,
    style: &WindowStyle,
    ex_style: &ExtendedWindowStyle,
    event: Option<WindowManagerEvent>,
    debug: &mut RuleDebug,
) -> bool {
    // The native snip surface belongs to Windows, not to a workspace. The
    // packaged tool shares its executable with the editor, and XamlWindow is a
    // generic class: only its observed capture caption identifies that window.
    // Reject these surfaces before manage overrides, independent of geometry.
    if exe_name.eq_ignore_ascii_case("ScreenClippingHost.exe")
        || (exe_name.eq_ignore_ascii_case("SnippingTool.exe")
            && (class == "SnipOverlayRootWindow"
                || (class == "XamlWindow" && title == "Snipping Tool Overlay")))
    {
        return false;
    }

    let regex_identifiers = REGEX_IDENTIFIERS.lock();

    let ignore_identifiers = IGNORE_IDENTIFIERS.lock();
    let should_ignore = if let Some(rule) = should_act(
        title,
        exe_name,
        class,
        path,
        &ignore_identifiers,
        &regex_identifiers,
    ) {
        debug.matches_ignore_identifier = Some(rule);
        true
    } else {
        false
    };

    let manage_identifiers = MANAGE_IDENTIFIERS.lock();
    let managed_override = if let Some(rule) = should_act(
        title,
        exe_name,
        class,
        path,
        &manage_identifiers,
        &regex_identifiers,
    ) {
        debug.matches_managed_override = Some(rule);
        true
    } else {
        false
    };

    let floating_identifiers = FLOATING_APPLICATIONS.lock();
    if let Some(rule) = should_act(
        title,
        exe_name,
        class,
        path,
        &floating_identifiers,
        &regex_identifiers,
    ) {
        debug.matches_floating_applications = Some(rule);
    }

    if should_ignore && !managed_override {
        return false;
    }

    let layered_whitelist = LAYERED_WHITELIST.lock();
    let mut allow_layered = if let Some(rule) = should_act(
        title,
        exe_name,
        class,
        path,
        &layered_whitelist,
        &regex_identifiers,
    ) {
        debug.matches_layered_whitelist = Some(rule);
        true
    } else {
        false
    };

    let known_layered_hwnds = transparency_manager::known_hwnds();

    allow_layered = if known_layered_hwnds.contains(&hwnd)
        // we always want to process hide events for windows with transparency, even on other
        // monitors, because we don't want to be left with ghost tiles
        || matches!(event, Some(WindowManagerEvent::Hide(_, _)))
    {
        debug.allow_layered_transparency = true;
        true
    } else {
        allow_layered
    };

    let allow_wsl2_gui = {
        let wsl2_ui_processes = WSL2_UI_PROCESSES.lock();
        let allow = wsl2_ui_processes.contains(exe_name);
        if allow {
            debug.matches_wsl2_gui = Some(exe_name.clone())
        }

        allow
    };

    let titlebars_removed = NO_TITLEBAR.lock();
    let allow_titlebar_removed = if let Some(rule) = should_act(
        title,
        exe_name,
        class,
        path,
        &titlebars_removed,
        &regex_identifiers,
    ) {
        debug.matches_no_titlebar = Some(rule);
        true
    } else {
        // Aether strips title bars ("title bars: strip") and marks those windows: without a caption they were
        // never managed again after a minimize / restore (2026-11-15)
        aether_caption_stripped(hwnd)
    };

    {
        let slow_application_identifiers = SLOW_APPLICATION_IDENTIFIERS.lock();
        let should_sleep = should_act(
            title,
            exe_name,
            class,
            path,
            &slow_application_identifiers,
            &regex_identifiers,
        )
        .is_some();

        if should_sleep {
            std::thread::sleep(Duration::from_millis(
                SLOW_APPLICATION_COMPENSATION_TIME.load(Ordering::SeqCst),
            ));
        }
    }

    if (allow_wsl2_gui || allow_titlebar_removed || style.contains(WindowStyle::CAPTION) && ex_style.contains(ExtendedWindowStyle::WINDOWEDGE))
        && !ex_style.contains(ExtendedWindowStyle::DLGMODALFRAME)
        // Get a lot of dupe events coming through that make the redrawing go crazy
        // on FocusChange events if I don't filter out this one. But, if we are
        // allowing a specific layered window on the whitelist (like Steam), it should
        // pass this check
        && (allow_layered || !ex_style.contains(ExtendedWindowStyle::LAYERED))
        || managed_override
    {
        return true;
    } else if let Some(event) = event {
        tracing::debug!(
            "ignoring (exe: {}, title: {}, event: {})",
            exe_name,
            title,
            event
        );
    }

    false
}

#[cfg(test)]
mod snipping_overlay_tests {
    use super::*;

    fn eligible(exe: &str, class: &str, title: &str, event: Option<WindowManagerEvent>) -> bool {
        // Keep these styles ordinarily eligible. The native overlay must not
        // depend on its initial bounds or styles being fully settled.
        window_is_eligible(
            0,
            &String::from(title),
            &String::from(exe),
            &String::from(class),
            "",
            &WindowStyle::CAPTION,
            &ExtendedWindowStyle::WINDOWEDGE,
            event,
            &mut RuleDebug::default(),
        )
    }

    #[test]
    fn dedicated_capture_host_is_never_workspace_managed() {
        for exe in ["ScreenClippingHost.exe", "SCREENCLIPPINGHOST.EXE"] {
            assert!(!eligible(exe, "CaptureClass", "Capture", None), "managed {exe}");
        }
    }

    #[test]
    fn packaged_capture_surfaces_are_never_workspace_managed() {
        use crate::winevent::WinEvent;

        let window = Window::from(0);
        for event in [
            None,
            Some(WindowManagerEvent::Show(WinEvent::ObjectShow, window)),
            Some(WindowManagerEvent::Show(WinEvent::ObjectNameChange, window)),
            Some(WindowManagerEvent::FocusChange(
                WinEvent::SystemForeground,
                window,
            )),
            Some(WindowManagerEvent::Manage(window)),
            Some(WindowManagerEvent::Hide(WinEvent::ObjectHide, window)),
            Some(WindowManagerEvent::Cloak(WinEvent::ObjectCloaked, window)),
        ] {
            for (exe, class, title) in [
                ("SnippingTool.exe", "XamlWindow", "Snipping Tool Overlay"),
                ("SNIPPINGTOOL.EXE", "XamlWindow", "Snipping Tool Overlay"),
                ("SnippingTool.exe", "SnipOverlayRootWindow", "Snipping Tool Overlay"),
                ("SnippingTool.exe", "SnipOverlayRootWindow", ""),
            ] {
                assert!(!eligible(exe, class, title, event), "managed {exe}: {class} {title:?} at {event:?}");
            }
        }
    }

    #[test]
    fn editor_and_unrelated_windows_remain_eligible() {
        for (exe, class, title) in [
            ("SnippingTool.exe", "XamlWindow", "Snipping Tool"),
            ("SnippingTool.exe", "XamlWindow", "Snipping Tool Overlay Preview"),
            ("SnippingTool.exe", "AnotherClass", "Snipping Tool Overlay"),
            ("ScreenClippingHostHelper.exe", "CaptureClass", "Capture"),
            ("AetherAdmissionFixture.exe", "XamlWindow", "Snipping Tool Overlay"),
            ("AetherAdmissionFixture.exe", "SnipOverlayRootWindow", "Snipping Tool Overlay"),
        ] {
            assert!(eligible(exe, class, title, None), "excluded {exe}: {class} {title:?}");
        }
    }
}

#[allow(clippy::cognitive_complexity, clippy::too_many_lines)]
pub fn should_act(
    title: &str,
    exe_name: &str,
    class: &str,
    path: &str,
    identifiers: &[MatchingRule],
    regex_identifiers: &HashMap<String, Regex>,
) -> Option<MatchingRule> {
    let mut matching_rule = None;
    for rule in identifiers {
        match rule {
            MatchingRule::Simple(identifier) => {
                if should_act_individual(
                    title,
                    exe_name,
                    class,
                    path,
                    identifier,
                    regex_identifiers,
                ) {
                    matching_rule = Some(rule.clone());
                };
            }
            MatchingRule::Composite(identifiers) => {
                let mut composite_results = vec![];
                for identifier in identifiers {
                    composite_results.push(should_act_individual(
                        title,
                        exe_name,
                        class,
                        path,
                        identifier,
                        regex_identifiers,
                    ));
                }

                if composite_results.iter().all(|&x| x) {
                    matching_rule = Some(rule.clone());
                }
            }
        }
    }

    matching_rule
}

pub fn should_act_individual(
    title: &str,
    exe_name: &str,
    class: &str,
    path: &str,
    identifier: &IdWithIdentifier,
    regex_identifiers: &HashMap<String, Regex>,
) -> bool {
    let mut should_act = false;

    match identifier.matching_strategy {
        None | Some(MatchingStrategy::Legacy) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if title.starts_with(&identifier.id) || title.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if class.starts_with(&identifier.id) || class.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if exe_name.eq(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if path.eq(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::Equals) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if title.eq(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if class.eq(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if exe_name.eq(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if path.eq(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::DoesNotEqual) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if !title.eq(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if !class.eq(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if !exe_name.eq(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if !path.eq(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::StartsWith) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if title.starts_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if class.starts_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if exe_name.starts_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if path.starts_with(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::DoesNotStartWith) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if !title.starts_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if !class.starts_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if !exe_name.starts_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if !path.starts_with(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::EndsWith) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if title.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if class.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if exe_name.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if path.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::DoesNotEndWith) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if !title.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if !class.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if !exe_name.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if !path.ends_with(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::Contains) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if title.contains(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if class.contains(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if exe_name.contains(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if path.contains(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::DoesNotContain) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if !title.contains(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if !class.contains(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if !exe_name.contains(&identifier.id) {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if !path.contains(&identifier.id) {
                    should_act = true;
                }
            }
        },
        Some(MatchingStrategy::Regex) => match identifier.kind {
            ApplicationIdentifier::Title => {
                if let Some(re) = regex_identifiers.get(&identifier.id)
                    && re.is_match(title)
                {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Class => {
                if let Some(re) = regex_identifiers.get(&identifier.id)
                    && re.is_match(class)
                {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Exe => {
                if let Some(re) = regex_identifiers.get(&identifier.id)
                    && re.is_match(exe_name)
                {
                    should_act = true;
                }
            }
            ApplicationIdentifier::Path => {
                if let Some(re) = regex_identifiers.get(&identifier.id)
                    && re.is_match(path)
                {
                    should_act = true;
                }
            }
        },
    }

    should_act
}

/// Aether (quickshell-windows window_decorations.cpp) sets these window properties on windows whose title bar it
/// removed: they are normal app windows, only without WS_CAPTION.
fn aether_caption_stripped(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetPropW;
    use windows::core::w;
    let hwnd = windows::Win32::Foundation::HWND(hwnd as _);
    unsafe { !GetPropW(hwnd, w!("AetherCaptionStripped")).is_invalid() || !GetPropW(hwnd, w!("AetherCaptionShift")).is_invalid() }
}
