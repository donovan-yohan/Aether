use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::sync::LazyLock;

/// windows hidden because the scrolling layout scrolled their column off the monitor (see update())
static SCROLLED_AWAY: LazyLock<parking_lot::Mutex<HashSet<isize>>> = LazyLock::new(|| parking_lot::Mutex::new(HashSet::new()));
use std::ffi::OsStr;
use std::fmt::Display;
use std::fmt::Formatter;
use std::io::Write;
use std::num::NonZeroUsize;
use std::sync::atomic::Ordering;

use crate::DATA_DIR;
use crate::DEFAULT_CONTAINER_PADDING;
use crate::DEFAULT_WORKSPACE_PADDING;
use crate::FloatingLayerBehaviour;
use crate::INITIAL_CONFIGURATION_LOADED;
use crate::KomorebiTheme;
use crate::NO_TITLEBAR;
use crate::REGEX_IDENTIFIERS;
use crate::REMOVE_TITLEBARS;
use crate::SocketMessage;
use crate::Wallpaper;
use crate::WindowContainerBehaviour;
use crate::border_manager;
use crate::container::Container;
use crate::core::Axis;
use crate::core::CustomLayout;
use crate::core::CycleDirection;
use crate::core::DefaultLayout;
use crate::core::Layout;
use crate::core::LayoutDefaultEntry;
use crate::core::LayoutOptions;
use crate::core::OperationDirection;
use crate::core::Rect;
use crate::lockable_sequence::LockableSequence;
use crate::modifier_drag_route::WorkspaceRouteIdentity;
use crate::ring::Ring;
use crate::should_act;
use crate::stackbar_manager;
use crate::stackbar_manager::STACKBAR_TAB_HEIGHT;
use crate::static_config::WorkspaceConfig;
use crate::window::Window;
use crate::window::WindowDetails;
use crate::windows_api::WindowsApi;
use color_eyre::eyre;
use color_eyre::eyre::OptionExt;
use komorebi_themes::Base16ColourPalette;
use komorebi_themes::KomorebiThemeCustom as Custom;
use serde::Deserialize;
use serde::Serialize;
use uds_windows::UnixStream;

#[derive(Clone, Copy)]
struct LauncherTile<'a> {
    hwnd: isize,
    owner: (u32, u32),
    consent: &'a dyn Fn() -> bool,
    staged: Option<Rect>,
    /// First admission compiles a geometry plan without writing or changing peer visibility.
    first_plan: Option<&'a FirstTilePlan<'a>>,
}

struct FirstTilePlan<'a> {
    moves: std::cell::Cell<Vec<(Window, Rect, bool)>>,
    split: Option<&'a crate::dwindle_tree::PreparedSplit>,
}

enum NewTile {
    Preselected(usize),
    First,
    Split { target: usize, side_by_side: bool, before: bool },
}

#[derive(Clone, Copy)]
pub(crate) enum FirstTileRoute {
    Destination,
    ActualDisplay,
}

pub(crate) enum FirstLauncherTile {
    Settled,
    PeerChanged,
}

#[allow(clippy::struct_field_names)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct Workspace {
    pub name: Option<String>,
    /// Explicitly ensured/created through the manual workspace commands.
    #[serde(skip)]
    pub(crate) numbered_persistent: bool,
    /// Overview incarnation in numbered mode, separate from desktop-reveal custody.
    #[serde(skip)]
    pub(crate) numbered_overview_identity: WorkspaceRouteIdentity,

    /// Live modifier-drop incarnation. Moved workspaces keep it; cloned/restored ones do not.
    #[serde(skip)]
    pub(crate) drag_route_identity: WorkspaceRouteIdentity,
    /// Receipt shared by display placement retries. A successful live placement
    /// settles this generation; clones and retired slots never inherit it.
    #[serde(skip)]
    pub(crate) placement_identity: WorkspaceRouteIdentity,
    /// Independently stamped by launcher leases. Clones and restored workspaces carry no lease.
    #[serde(skip)]
    pub(crate) launch_identity: WorkspaceRouteIdentity,
    pub containers: Ring<Container>,
    pub monocle_container: Option<Container>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monocle_container_restore_idx: Option<usize>,
    pub maximized_window: Option<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximized_window_restore_idx: Option<usize>,
    pub floating_windows: Ring<Window>,
    pub layout: Layout,
    #[serde(skip)]
    pub(crate) layout_source: crate::hypr::display_layout::WorkspaceLayoutSource,
    /// The base displaced by a threshold rule. `layout` is the effective value.
    #[serde(skip)]
    pub(crate) layout_base: Option<Layout>,
    /// A display-bound workspace keeps reversible overrides across transplants.
    #[serde(skip)]
    pub(crate) preserve_layout_base: bool,
    #[serde(skip)]
    pub(crate) display_scrolling_columns: Option<usize>,
    /// A live column choice must not replace unrelated configured layout options.
    #[serde(skip)]
    pub(crate) scrolling_columns_override: Option<NonZeroUsize>,
    pub layout_options: Option<LayoutOptions>,
    pub layout_rules: Vec<(usize, Layout)>,
    /// Threshold-based layout options rules (container_count >= threshold -> use these options).
    /// Sorted by threshold ascending at load time.
    #[serde(default)]
    pub layout_options_rules: Vec<(usize, LayoutOptions)>,
    /// Cached per-layout defaults from the global `layout_defaults` config setting.
    /// Pre-sorted at config load time; used as fallback when workspace has no overrides.
    #[serde(skip)]
    pub(crate) layout_defaults_cache: HashMap<DefaultLayout, CachedLayoutDefault>,
    pub work_area_offset_rules: Vec<(usize, Rect)>,
    pub layout_flip: Option<Axis>,
    pub workspace_padding: Option<i32>,
    pub container_padding: Option<i32>,
    pub latest_layout: Vec<Rect>,
    pub resize_dimensions: Vec<Option<Rect>>,
    pub tile: bool,
    pub work_area_offset: Option<Rect>,
    pub apply_window_based_work_area_offset: bool,
    pub window_container_behaviour: Option<WindowContainerBehaviour>,
    pub window_container_behaviour_rules: Option<Vec<(usize, WindowContainerBehaviour)>>,
    pub float_override: Option<bool>,
    #[serde(skip)]
    pub globals: WorkspaceGlobals,
    pub layer: WorkspaceLayer,
    pub floating_layer_behaviour: Option<FloatingLayerBehaviour>,
    pub wallpaper: Option<Wallpaper>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_config: Option<WorkspaceConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preselected_container_idx: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub promotion_swap_container_idx: Option<usize>,
}

#[derive(Debug, Default, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub enum WorkspaceLayer {
    #[default]
    Tiling,
    Floating,
}

impl Display for WorkspaceLayer {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            WorkspaceLayer::Tiling => write!(f, "Tiling"),
            WorkspaceLayer::Floating => write!(f, "Floating"),
        }
    }
}

impl_ring_elements!(Workspace, Container);
impl_ring_elements!(Workspace, Window, "floating_window");

impl Default for Workspace {
    fn default() -> Self {
        let mut workspace = Self {
            name: None,
            numbered_persistent: false,
            numbered_overview_identity: Default::default(),
            drag_route_identity: WorkspaceRouteIdentity::default(),
            placement_identity: WorkspaceRouteIdentity::default(),
            launch_identity: WorkspaceRouteIdentity::default(),
            containers: Ring::default(),
            monocle_container: None,
            maximized_window: None,
            maximized_window_restore_idx: None,
            monocle_container_restore_idx: None,
            floating_windows: Ring::default(),
            layout: Layout::Default(DefaultLayout::BSP),
            layout_source: Default::default(),
            layout_base: None,
            preserve_layout_base: false,
            display_scrolling_columns: None,
            scrolling_columns_override: None,
            layout_options: None,
            layout_rules: vec![],
            layout_options_rules: vec![],
            layout_defaults_cache: HashMap::new(),
            work_area_offset_rules: vec![],
            layout_flip: None,
            workspace_padding: Option::from(DEFAULT_WORKSPACE_PADDING.load(Ordering::SeqCst)),
            container_padding: Option::from(DEFAULT_CONTAINER_PADDING.load(Ordering::SeqCst)),
            latest_layout: vec![],
            resize_dimensions: vec![],
            tile: true,
            work_area_offset: None,
            apply_window_based_work_area_offset: true,
            window_container_behaviour: None,
            window_container_behaviour_rules: None,
            float_override: None,
            layer: Default::default(),
            floating_layer_behaviour: Default::default(),
            globals: Default::default(),
            workspace_config: None,
            wallpaper: None,
            preselected_container_idx: None,
            promotion_swap_container_idx: None,
        };
        crate::hypr::apply_numbered_workspace_defaults(&mut workspace);
        workspace
    }
}

#[derive(Debug)]
pub enum WorkspaceWindowLocation {
    Monocle(usize), // window_idx
    Maximized,
    Container(usize, usize), // container_idx, window_idx
    Floating(usize),         // idx in floating_windows
}

#[derive(Debug, Default, Copy, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
/// Settings setup either by the parent monitor or by the `WindowManager`
pub struct WorkspaceGlobals {
    pub container_padding: Option<i32>,
    pub workspace_padding: Option<i32>,
    pub border_width: i32,
    pub border_offset: i32,
    pub work_area: Rect,
    pub work_area_offset: Option<Rect>,
    pub window_based_work_area_offset: Option<Rect>,
    pub window_based_work_area_offset_limit: isize,
    pub floating_layer_behaviour: Option<FloatingLayerBehaviour>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
/// Cached per-layout default options (pre-sorted rules) derived from the global `layout_defaults`.
pub(crate) struct CachedLayoutDefault {
    pub layout_options: Option<LayoutOptions>,
    /// Threshold-based rules, sorted by threshold ascending at load time
    pub layout_options_rules: Vec<(usize, LayoutOptions)>,
}

/// Convert an optional HashMap of threshold-based layout options rules into a Vec sorted by
/// threshold ascending.
fn sorted_layout_options_rules(
    rules: Option<&HashMap<usize, LayoutOptions>>,
) -> Vec<(usize, LayoutOptions)> {
    match rules {
        Some(rules) => {
            let mut sorted: Vec<(usize, LayoutOptions)> =
                rules.iter().map(|(t, o)| (*t, *o)).collect();
            sorted.sort_by_key(|(t, _)| *t);
            sorted
        }
        None => vec![],
    }
}

/// Find the highest matching threshold rule for the given container count.
/// Rules must be sorted by threshold ascending.
fn resolve_threshold_match(
    rules: &[(usize, LayoutOptions)],
    container_count: usize,
) -> Option<LayoutOptions> {
    rules
        .iter()
        .rev()
        .find(|(threshold, _)| container_count >= *threshold)
        .map(|(_, opts)| *opts)
}

impl Workspace {
    pub(crate) fn set_explicit_layout(&mut self, layout: Layout) {
        self.layout_source = crate::hypr::display_layout::WorkspaceLayoutSource::Explicit;
        self.set_layout_base(layout);
    }

    pub(crate) fn set_layout_base(&mut self, layout: Layout) {
        self.layout_base = None;
        self.layout = layout;
        if self.preserve_layout_base {
            self.apply_layout_rules();
        }
    }

    pub(crate) fn apply_global_layout(&mut self, layout: DefaultLayout, protect_explicit: bool) {
        use crate::hypr::display_layout::WorkspaceLayoutSource;
        match &mut self.layout_source {
            WorkspaceLayoutSource::DisplayDefault { fallback } => {
                *fallback = Layout::Default(layout)
            }
            WorkspaceLayoutSource::Explicit if protect_explicit => {}
            _ => {
                self.layout_source = WorkspaceLayoutSource::Inherited;
                self.preserve_layout_base = protect_explicit;
                self.set_layout_base(Layout::Default(layout));
            }
        }
    }

    pub(crate) fn apply_display_layout_default(&mut self, layout: Option<DefaultLayout>) -> bool {
        use crate::hypr::display_layout::WorkspaceLayoutSource;
        if self.layout_source == WorkspaceLayoutSource::Explicit {
            if layout.is_some() && !self.preserve_layout_base {
                self.preserve_layout_base = true;
                let previous = self.layout.clone();
                self.apply_layout_rules();
                return previous != self.layout;
            }
            return false;
        }
        let next = if let Some(layout) = layout {
            self.preserve_layout_base = true;
            if self.layout_source == WorkspaceLayoutSource::Inherited {
                self.layout_source = WorkspaceLayoutSource::DisplayDefault {
                    fallback: self.layout_base.as_ref().unwrap_or(&self.layout).clone(),
                };
            }
            Layout::Default(layout)
        } else if let WorkspaceLayoutSource::DisplayDefault { fallback } = &self.layout_source {
            let fallback = fallback.clone();
            self.layout_source = WorkspaceLayoutSource::Inherited;
            fallback
        } else {
            return false;
        };
        let previous = self.layout.clone();
        self.set_layout_base(next);
        self.layout != previous
    }

    pub(crate) fn retire_explicit_layout(&mut self, display_default: Option<DefaultLayout>) {
        use crate::hypr::display_layout::WorkspaceLayoutSource;
        if self.layout_source == WorkspaceLayoutSource::Explicit {
            self.layout_source = WorkspaceLayoutSource::Inherited;
            if display_default.is_some() {
                self.set_layout_base(Self::default().layout);
                self.apply_display_layout_default(display_default);
            }
        }
    }

    pub fn load_static_config(
        &mut self,
        config: &WorkspaceConfig,
        layout_defaults: Option<&HashMap<DefaultLayout, LayoutDefaultEntry>>,
    ) -> eyre::Result<()> {
        self.name = Option::from(config.name.clone());

        self.container_padding = config.container_padding;

        self.workspace_padding = config.workspace_padding;

        if let Some(layout) = &config.layout {
            self.set_explicit_layout(Layout::Default(*layout));
        }

        #[allow(deprecated)]
        if let Some(pathbuf) = &config.custom_layout {
            let layout = CustomLayout::from_path(pathbuf)?;
            self.set_explicit_layout(Layout::Custom(layout));
        }

        #[allow(deprecated)]
        {
            self.tile = !(config.custom_layout.is_none()
                && config.layout.is_none()
                && config.tile.is_none()
                || config.tile.is_some_and(|tile| !tile));
        }

        let mut all_layout_rules = vec![];
        if let Some(layout_rules) = &config.layout_rules {
            for (count, rule) in layout_rules {
                all_layout_rules.push((*count, Layout::Default(*rule)));
            }

            all_layout_rules.sort_by_key(|(i, _)| *i);
            self.tile = true;
        }

        self.layout_rules = all_layout_rules.clone();

        #[allow(deprecated)]
        if let Some(layout_rules) = &config.custom_layout_rules {
            for (count, pathbuf) in layout_rules {
                let rule = CustomLayout::from_path(pathbuf)?;
                all_layout_rules.push((*count, Layout::Custom(rule)));
            }

            all_layout_rules.sort_by_key(|(i, _)| *i);
            self.tile = true;
            self.layout_rules = all_layout_rules;
        }

        let mut all_work_area_offset_rules = vec![];
        if let Some(work_area_offset_rules) = &config.work_area_offset_rules {
            for (count, rect) in work_area_offset_rules {
                all_work_area_offset_rules.push((*count, *rect));
            }
            all_work_area_offset_rules.sort_by_key(|(i, _)| *i);
            self.work_area_offset_rules = all_work_area_offset_rules;
        }

        self.work_area_offset = config.work_area_offset;

        self.apply_window_based_work_area_offset =
            config.apply_window_based_work_area_offset.unwrap_or(true);

        self.window_container_behaviour = config.window_container_behaviour;

        if let Some(window_container_behaviour_rules) = &config.window_container_behaviour_rules {
            if window_container_behaviour_rules.is_empty() {
                self.window_container_behaviour_rules = None;
            } else {
                let mut all_rules = vec![];
                for (count, behaviour) in window_container_behaviour_rules {
                    all_rules.push((*count, *behaviour));
                }

                all_rules.sort_by_key(|(i, _)| *i);
                self.window_container_behaviour_rules = Some(all_rules);
            }
        } else {
            self.window_container_behaviour_rules = None;
        }

        self.float_override = config.float_override;
        self.layout_flip = config.layout_flip;
        self.floating_layer_behaviour = config.floating_layer_behaviour;
        self.wallpaper = config.wallpaper.clone();

        // Load layout options directly (LayoutOptions is used in both config and runtime)
        self.layout_options = config.layout_options;

        // Load threshold-based layout options rules, sorted by threshold ascending
        self.layout_options_rules =
            sorted_layout_options_rules(config.layout_options_rules.as_ref());

        tracing::debug!(
            "Workspace '{}' loaded layout_options: {:?}, layout_options_rules: {} entries",
            self.name.as_deref().unwrap_or("unnamed"),
            self.layout_options,
            self.layout_options_rules.len(),
        );

        // Cache per-layout defaults from global layout_defaults, pre-sorting rules
        self.layout_defaults_cache = if let Some(defaults) = layout_defaults {
            defaults
                .iter()
                .map(|(layout, entry)| {
                    (
                        *layout,
                        CachedLayoutDefault {
                            layout_options: entry.layout_options,
                            layout_options_rules: sorted_layout_options_rules(
                                entry.layout_options_rules.as_ref(),
                            ),
                        },
                    )
                })
                .collect()
        } else {
            HashMap::new()
        };

        self.workspace_config = Some(config.clone());

        Ok(())
    }

    /// Compute effective layout options using the complete-replacement cascade:
    ///
    /// If the workspace defines EITHER `layout_options` OR `layout_options_rules`,
    /// it completely replaces the global `layout_defaults` for this layout.
    /// Global defaults are only used when the workspace has NEITHER setting.
    ///
    /// Within the effective source (workspace or global):
    ///   1. Try threshold match from rules (highest matching threshold wins)
    ///   2. If a rule matches -> use it (full replacement of base)
    ///   3. Else -> use the base `layout_options`
    pub(crate) fn effective_layout_options(&self) -> Option<LayoutOptions> {
        let (base, rules) = self.layout_options_source();
        resolve_threshold_match(rules, self.containers().len()).or(base)
    }

    pub(crate) fn scrolling_columns(&self) -> Option<usize> {
        if let Some(count) = self.scrolling_columns_override {
            return Some(count.get());
        }
        self.effective_layout_options()
            .and_then(|options| options.scrolling)
            .map(|scrolling| scrolling.columns)
            .filter(|&n| n > 0)
            .or(self.display_scrolling_columns)
    }

    pub(crate) fn has_active_layout_options_rule(&self) -> bool {
        resolve_threshold_match(self.layout_options_source().1, self.containers().len()).is_some()
    }

    fn layout_options_source(&self) -> (Option<LayoutOptions>, &[(usize, LayoutOptions)]) {
        let has_workspace_overrides =
            self.layout_options.is_some() || !self.layout_options_rules.is_empty();

        if has_workspace_overrides {
            (self.layout_options, &self.layout_options_rules)
        } else {
            match &self.layout {
                Layout::Default(dl) => match self.layout_defaults_cache.get(dl) {
                    Some(entry) => (entry.layout_options, &entry.layout_options_rules),
                    None => (None, &[]),
                },
                Layout::Custom(_) => (None, &[]),
            }
        }
    }

    pub fn hide(&mut self, omit: Option<isize>) {
        for window in self.floating_windows_mut().iter_mut().rev() {
            let mut should_hide = omit.is_none();

            if !should_hide
                && let Some(omit) = omit
                && omit != window.hwnd
            {
                should_hide = true
            }

            if should_hide {
                window.hide();
            }
        }

        for container in self.containers_mut() {
            container.hide(omit)
        }

        if let Some(window) = self.maximized_window {
            window.hide();
        }

        if let Some(container) = &self.monocle_container {
            container.hide(omit)
        }
    }

    pub fn apply_wallpaper(
        &self,
        hmonitor: isize,
        monitor_wp: &Option<Wallpaper>,
    ) -> eyre::Result<()> {
        if let Some(wallpaper) = self.wallpaper.as_ref().or(monitor_wp.as_ref()) {
            if let Err(error) = WindowsApi::set_wallpaper(&wallpaper.path, hmonitor) {
                tracing::error!("failed to set wallpaper: {error}");
            }

            if wallpaper.generate_theme.unwrap_or(true) {
                let variant = wallpaper
                    .theme_options
                    .as_ref()
                    .and_then(|t| t.theme_variant)
                    .unwrap_or_default();

                let cached_palette = DATA_DIR.join(format!(
                    "{}.base16.{variant}.json",
                    wallpaper
                        .path
                        .file_name()
                        .unwrap_or(OsStr::new("tmp"))
                        .to_string_lossy()
                ));

                let mut base16_palette = None;

                if cached_palette.is_file() {
                    tracing::info!(
                        "colour palette for wallpaper {} found in cache",
                        cached_palette.display()
                    );

                    // this code is VERY slow on debug builds - should only be a one-time issue when loading
                    // an uncached wallpaper
                    if let Ok(palette) = serde_json::from_str::<Base16ColourPalette>(
                        &std::fs::read_to_string(&cached_palette)?,
                    ) {
                        base16_palette = Some(palette);
                    }
                };

                if base16_palette.is_none() {
                    base16_palette =
                        komorebi_themes::generate_base16_palette(&wallpaper.path, variant).ok();

                    std::fs::write(
                        &cached_palette,
                        serde_json::to_string_pretty(&base16_palette)?,
                    )?;

                    tracing::info!(
                        "colour palette for wallpaper {} cached",
                        cached_palette.display()
                    );
                }

                if let Some(palette) = base16_palette {
                    let komorebi_theme = KomorebiTheme::Custom(Custom {
                        colours: Box::new(palette),
                        single_border: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.single_border),
                        stack_border: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.stack_border),
                        monocle_border: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.monocle_border),
                        floating_border: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.floating_border),
                        unfocused_border: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.unfocused_border),
                        unfocused_locked_border: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.unfocused_locked_border),
                        stackbar_focused_text: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.stackbar_focused_text),
                        stackbar_unfocused_text: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.stackbar_unfocused_text),
                        stackbar_background: wallpaper
                            .theme_options
                            .as_ref()
                            .and_then(|o| o.stackbar_background),
                        bar_accent: wallpaper.theme_options.as_ref().and_then(|o| o.bar_accent),
                    });

                    let bytes = SocketMessage::Theme(Box::new(komorebi_theme)).as_bytes()?;

                    let socket = DATA_DIR.join("komorebi.sock");
                    match UnixStream::connect(socket) {
                        Ok(mut stream) => {
                            if let Err(error) = stream.write_all(&bytes) {
                                tracing::error!("failed to send theme update message: {error}")
                            }
                        }
                        Err(error) => {
                            tracing::error!("{error}")
                        }
                    }
                }
            }
        }

        Ok(())
    }

    pub fn restore(
        &mut self,
        mouse_follows_focus: bool,
        hmonitor: isize,
        monitor_wp: &Option<Wallpaper>,
    ) -> eyre::Result<()> {
        if let Some(window) = self.restore_visibility() {
            window.focus(mouse_follows_focus)?;
        }
        self.apply_wallpaper(hmonitor, monitor_wp)
    }

    /// Restore the visible stack members without native activation or palette work.
    /// Return the usual focus candidate for callers which also own the native focus change.
    pub(crate) fn restore_visibility(&mut self) -> Option<Window> {
        self.restore_visibility_with(Window::restore)
    }

    /// Keep the same stack/monocle/floating/maximized selection and ordering
    /// when an inverse has authority for only some of those windows.
    pub(crate) fn restore_visibility_with(
        &mut self,
        mut restore: impl FnMut(Window),
    ) -> Option<Window> {
        if let Some(window) = self.presented_monocle() {
            restore(*window);
            return Some(*window);
        }

        for container in self.containers() {
            if let Some(&window) = container.focused_window() {
                restore(window);
            }
        }

        if let Some(container) = self.focused_container_mut() {
            container.focus_window(container.focused_window_idx());
        }

        for window in self.floating_windows() {
            restore(*window);
        }

        // Do this here to make sure that an error doesn't stop the restoration of other windows
        // Maximised windows and floating windows should always be drawn at the top of the Z order
        // when switching to a workspace
        if let Some(maximized_window) = self.maximized_window {
            restore(maximized_window);
        }
        self.restore_focus_candidate()
    }

    /// The normal target for keyboard selection, without restoring or activating it.
    pub(crate) fn restore_focus_candidate(&self) -> Option<Window> {
        self.presented_monocle()
            .copied()
            .or(self.maximized_window)
            .or_else(|| {
                self.containers()
                    .get(self.focused_container_idx())
                    .and_then(|container| container.focused_window().copied())
                    .filter(|_| matches!(self.layer, WorkspaceLayer::Tiling))
                    .or_else(|| self.focused_floating_window().copied())
            })
    }

    // A populated monocle is the only window group restored on selection.
    pub(crate) fn presented_monocle(&self) -> Option<&Window> {
        self.monocle_container.as_ref()?.focused_window()
    }

    pub(crate) fn layout_area(&self) -> Rect {
        let workspace_padding = self
            .workspace_padding
            .or(self.globals.workspace_padding)
            .unwrap_or_default();
        let work_area = self.globals.work_area;
        let window_based_work_area_offset = self.globals.window_based_work_area_offset;
        let window_based_work_area_offset_limit = self.globals.window_based_work_area_offset_limit;
        let mut rules_work_area_offset = None;

        if !self.work_area_offset_rules.is_empty() {
            let count = if self.monocle_container.is_some() {
                1
            } else {
                self.containers().len()
            };

            for (threshold, work_area_offset_rule) in &self.work_area_offset_rules {
                if count >= *threshold {
                    rules_work_area_offset = Some(*work_area_offset_rule);
                }
            }
        };

        let work_area_offset = rules_work_area_offset
            .or(self.work_area_offset)
            .or(self.globals.work_area_offset);

        let mut adjusted_work_area = work_area_offset.map_or_else(
            || work_area,
            |offset| {
                let mut with_offset = work_area;
                with_offset.left += offset.left;
                with_offset.top += offset.top;
                with_offset.right -= offset.right;
                with_offset.bottom -= offset.bottom;

                with_offset
            },
        );
        if (self.containers().len() <= window_based_work_area_offset_limit as usize
            || self.monocle_container.is_some() && window_based_work_area_offset_limit > 0)
            && self.apply_window_based_work_area_offset
        {
            adjusted_work_area = window_based_work_area_offset.map_or_else(
                || adjusted_work_area,
                |offset| {
                    let mut with_offset = adjusted_work_area;
                    with_offset.left += offset.left;
                    with_offset.top += offset.top;
                    with_offset.right -= offset.right;
                    with_offset.bottom -= offset.bottom;

                    with_offset
                },
            );
        }

        adjusted_work_area.add_padding(workspace_padding);

        adjusted_work_area
    }

    fn calculate_tiles(
        &self,
        adjusted_work_area: Rect,
        container_padding: i32,
        projection_only: bool,
        resize_dimensions: &[Option<Rect>],
        split: Option<&crate::dwindle_tree::PreparedSplit>,
    ) -> Vec<Rect> {
        let Some(count) = NonZeroUsize::new(self.containers().len()) else {
            return Vec::new();
        };
        // Both placement and overview use the same Niri strip. Do not run the
        // fixed-width arrangement first: it divides by the unbounded count.
        if matches!(self.layout, Layout::Default(DefaultLayout::Scrolling)) {
            let widths: Vec<_> = self.containers().iter().map(|c| c.column_width).collect();
            return crate::niri::calculate_columns(
                &adjusted_work_area,
                &widths,
                self.focused_container_idx(),
                &self.latest_layout,
                container_padding,
                self.scrolling_columns(),
                !projection_only,
            );
        }
        let effective_layout_options = self.effective_layout_options();

        let mut layouts = self.layout.as_boxed_arrangement().calculate(
            &adjusted_work_area,
            count,
            Some(container_padding),
            self.layout_flip,
            resize_dimensions,
            self.focused_container_idx(),
            effective_layout_options,
            &self.latest_layout,
        );
        // Aether: Hyprland's dwindle tree (windows placed anywhere by the mouse, see dwindle_tree.rs)
        if matches!(self.layout, Layout::Default(DefaultLayout::BSP)) {
            if let Some(d) = effective_layout_options.and_then(|o| o.dwindle) {
                let ids: Vec<String> = self.containers().iter().map(|c| c.id.clone()).collect();
                let tree_layout = if projection_only {
                    crate::dwindle_tree::project_layout
                } else {
                    crate::dwindle_tree::layout
                };
                let params = crate::dwindle_tree::Params::from(&d);
                let computed = match split {
                    Some(split) => split.project(&ids, &adjusted_work_area, container_padding, params),
                    None => tree_layout(&ids, &adjusted_work_area, container_padding, params),
                };
                if let Some(tree) = computed {
                    layouts = tree;
                }
            }
        }
        layouts
    }

    fn prepare_arrangement_resize(&mut self, preserve_resize: bool) -> Option<Vec<Option<Rect>>> {
        if self.preserve_layout_base {
            self.apply_layout_rules();
        }
        let constrained_resize = self.constrain_arrangement_resize(preserve_resize);
        if !self.preserve_layout_base {
            self.apply_layout_rules();
        }
        constrained_resize
    }

    /// Use the placement planner on a disposable copy, without native placement or changing
    /// the live workspace's scrolling anchor, resize history or container focus.
    pub(crate) fn project_tiles(&self) -> Vec<Option<Rect>> {
        let mut workspace = self.clone();
        let constrained = workspace.prepare_arrangement_resize(false);
        let area = workspace.layout_area();
        let padding = workspace
            .container_padding
            .or(workspace.globals.container_padding)
            .unwrap_or_default();
        let scrolling = matches!(workspace.layout, Layout::Default(DefaultLayout::Scrolling));
        let tiles = workspace.calculate_tiles(area, padding, true,
            constrained.as_deref().unwrap_or(&workspace.resize_dimensions), None);
        workspace
            .containers()
            .iter()
            .enumerate()
            .map(|(i, container)| {
                let mut rect = *tiles.get(i)?;
                if !Self::tile_is_visible(scrolling, area, rect) {
                    return None;
                }
                Self::decorate_tile(
                    &mut rect,
                    workspace.globals.border_offset,
                    workspace.globals.border_width,
                    padding,
                    container.windows().len(),
                );
                Some(rect)
            })
            .collect()
    }

    fn tile_is_visible(scrolling: bool, area: Rect, rect: Rect) -> bool {
        !scrolling
            || (rect.left >= area.left - 4 && rect.left + rect.right <= area.left + area.right + 4)
    }

    // Only a camera move has the same columns at both ends. The cached layout
    // has borders on visible tiles only; normalize hidden tiles before comparing.
    fn animate_scroll(&self, area: Rect, layouts: &[Rect], padding: i32) -> bool {
        if layouts.len() != self.latest_layout.len() || layouts.len() != self.containers().len() {
            return false;
        }
        let mut strip = Vec::new();
        let mut entered = false;
        let mut exited = false;
        {
            let hidden = SCROLLED_AWAY.lock();
            for ((container, &old), &new) in self.containers().iter().zip(&self.latest_layout).zip(layouts) {
                let Some(window) = container.focused_window() else { return false };
                let was_hidden = hidden.contains(&window.hwnd);
                let leaving = !Self::tile_is_visible(true, area, new);
                let decorate = |mut rect| {
                    Self::decorate_tile(
                        &mut rect, self.globals.border_offset, self.globals.border_width,
                        padding, container.windows().len(),
                    );
                    rect
                };
                let from = if was_hidden { decorate(old) } else { old };
                let to = decorate(new);
                // Partial columns are parked, not painted. Don't expose a sliver
                // that would vanish again when handing back to the real windows.
                if from.top != to.top || from.right != to.right || from.bottom != to.bottom
                    || (was_hidden && from.left < area.left + area.right && from.left + from.right > area.left)
                    || (leaving && to.left < area.left + area.right && to.left + to.right > area.left)
                {
                    return false;
                }
                entered |= was_hidden && !leaving;
                exited |= !was_hidden && leaving;
                strip.push((window.hwnd, from, to, was_hidden));
            }
        }
        entered && exited && crate::animation::workspace::scroll_strip(self, &strip)
    }

    fn decorate_tile(
        layout: &mut Rect,
        border_offset: i32,
        border_width: i32,
        container_padding: i32,
        window_count: usize,
    ) {
        layout.add_padding(border_offset);
        layout.add_padding(border_width);
        if stackbar_manager::should_have_stackbar(window_count) {
            let tab_height = STACKBAR_TAB_HEIGHT.load(Ordering::SeqCst);
            let total_height = tab_height + container_padding;
            layout.top += total_height;
            layout.bottom -= total_height;
        }
    }

    pub fn update(&mut self) -> eyre::Result<()> {
        self.update_placement(false)
    }

    pub(crate) fn update_after_display_layout_change(&mut self) -> eyre::Result<()> {
        self.update_placement(true)
    }

    fn update_placement(&mut self, preserve_resize: bool) -> eyre::Result<()> {
        if self.update_inner(true, None, preserve_resize, None)? {
            self.placement_identity = Default::default();
        } else if preserve_resize || self.placement_identity.get().is_some() {
            // A startup no-op must not retire either display owner's pending work.
            eyre::bail!("workspace placement deferred until configuration loads");
        }
        Ok(())
    }

    pub(crate) fn update_overview_tiles(&mut self) -> eyre::Result<Vec<Option<Rect>>> {
        let mut projection = Vec::new();
        self.update_inner(false, Some(&mut projection), false, None)?;
        Ok(projection)
    }

    /// The overview already supplied the transition. Never schedule a movement/slide
    /// cleanup, or issue an activating SW_MAXIMIZE for a managed maximized window.
    pub(crate) fn update_after_overview_selection(&mut self) -> eyre::Result<()> {
        if self.maximized_window.is_none() {
            if self.update_inner(false, None, false, None)? {
                self.placement_identity = Default::default();
            } else if self.placement_identity.get().is_some() {
                eyre::bail!("workspace placement deferred until configuration loads");
            }
        }
        Ok(())
    }

    pub(crate) fn project_launcher_tile(&self, container: &Container) -> Option<Rect> {
        let mut preview = self.clone();
        let i = preview.insert_container_at_idx(preview.containers().len(), container.clone());
        preview.project_tiles().get(i).copied().flatten()
    }

    /// Stage a new standalone tile, never an insertion into a stack. A late
    /// refusal cannot leave its child in this workspace or change peer visibility.
    pub(crate) fn admit_launcher_tile(
        &mut self,
        window: Window,
        owner: (u32, u32),
        monitor: isize,
        route: FirstTileRoute,
    ) -> eyre::Result<FirstLauncherTile> {
        if !INITIAL_CONFIGURATION_LOADED.load(Ordering::SeqCst) {
            eyre::bail!("launcher placement deferred until configuration loads");
        }
        // Bind the live members before calculating a trial layout. The writer
        // may validate these owners, but must never replace them with a new sample.
        let peer_owners: HashMap<_, _> = self.containers().iter()
            .flat_map(|container| container.windows())
            .map(|peer| (peer.hwnd, WindowsApi::window_thread_process_id(peer.hwnd)))
            .collect();
        let measured = self.measure_new_tile();
        let consent = || !crate::quit::requested();
        let on_target = || {
            crate::hypr::launch_workspace::exact_window_monitor(window.hwnd) == monitor
                && WindowsApi::window_thread_process_id(window.hwnd) == owner
        };
        let may_start = || {
            (matches!(route, FirstTileRoute::Destination) || on_target()) && consent()
        };
        if !may_start() || WindowsApi::window_thread_process_id(window.hwnd) != owner {
            eyre::bail!("launcher tile lost its route during split measurement");
        }
        let mut trial = self.clone();
        let split = trial.insert_new_tile(window, measured, true);
        trial.layer = WorkspaceLayer::Tiling;
        let planned = self.plan_first_launcher_tile(&mut trial, window, owner, &consent, &peer_owners, split.as_ref());
        let result = planned.and_then(|(child, peers)| {
            WindowsApi::launcher_first_tile(window.hwnd, owner, child, &peers, &may_start, &consent, &on_target, |current| {
                let current = match split {
                    Some(split) => split.commit_if(current),
                    None => current(),
                };
                if !current {
                    return false;
                }
                // Preserve live workspace and pending display-layout identities.
                self.containers = trial.containers;
                self.preselected_container_idx = trial.preselected_container_idx;
                self.resize_dimensions = trial.resize_dimensions;
                self.latest_layout = trial.latest_layout;
                self.layout = trial.layout;
                self.layout_base = trial.layout_base;
                self.window_container_behaviour = trial.window_container_behaviour;
                self.layer = trial.layer;
                true
            })
        });
        if !matches!(result, Ok(true)) {
            if matches!(result, Ok(false)) || peer_owners.iter().any(|(&hwnd, &owner)| {
                owner.0 == 0 || owner.1 == 0 || WindowsApi::window_thread_process_id(hwnd) != owner
            }) {
                return Ok(FirstLauncherTile::PeerChanged);
            }
            result?;
        }
        Ok(FirstLauncherTile::Settled)
    }

    fn plan_first_launcher_tile(
        &self,
        trial: &mut Self,
        window: Window,
        owner: (u32, u32),
        consent: &dyn Fn() -> bool,
        peer_owners: &HashMap<isize, (u32, u32)>,
        split: Option<&crate::dwindle_tree::PreparedSplit>,
    ) -> eyre::Result<(Rect, Vec<crate::windows_api::LauncherPeerPlacement>)> {
        let first = FirstTilePlan { moves: std::cell::Cell::new(Vec::new()), split };
        let plan = LauncherTile { hwnd: window.hwnd, owner, consent, staged: None, first_plan: Some(&first) };
        if !trial.update_inner(false, None, false, Some(plan))? {
            eyre::bail!("launcher placement deferred until configuration loads");
        }
        let mut child = None;
        let mut peers = Vec::new();
        for (member, rect, _) in first.moves.into_inner() {
            if member == window {
                if child.replace(rect).is_some() {
                    eyre::bail!("launcher layout has duplicate child membership");
                }
            } else {
                let owner = *peer_owners.get(&member.hwnd).ok_or_eyre("launcher layout has an unobserved peer")?;
                peers.push((member.hwnd, owner, rect));
            }
        }
        Ok((child.ok_or_eyre("launcher tile has no visible projection")?, peers))
    }

    pub(crate) fn update_launcher_tiles(
        &mut self,
        hwnd: isize,
        owner: (u32, u32),
        consent: &dyn Fn() -> bool,
        staged: Option<Rect>,
    ) -> eyre::Result<()> {
        if !self.update_inner(false, None, false, Some(LauncherTile { hwnd, owner, consent, staged, first_plan: None }))? {
            eyre::bail!("launcher placement deferred until configuration loads");
        }
        Ok(())
    }

    pub(crate) fn layout_rule(&self) -> Option<&Layout> {
        self.layout_rules
            .iter()
            .rev()
            .find_map(|(threshold, layout)| {
                (self.containers().len() >= *threshold).then_some(layout)
            })
    }

    fn apply_layout_rules(&mut self) {
        if let Some(layout) = self.layout_rule().cloned() {
            self.layout_base.get_or_insert_with(|| self.layout.clone());
            self.layout = layout;
        } else if self.preserve_layout_base && let Some(base) = self.layout_base.take() {
            self.layout = base;
        }
    }

    fn update_inner(
        &mut self,
        animate: bool,
        mut projection: Option<&mut Vec<Option<Rect>>>,
        preserve_resize: bool,
        launcher: Option<LauncherTile<'_>>,
    ) -> eyre::Result<bool> {
        if !INITIAL_CONFIGURATION_LOADED.load(Ordering::SeqCst) {
            return Ok(false);
        }

        // Aether: a minimized window is not laid out. The minimize event only cleared windows of the focused
        // workspace, and windows already minimized when they were managed (at start, adoption, or created
        // minimized) kept an empty tile forever - the visible windows got squeezed into what was left. Restoring
        // the window shows it again, which manages it anew (2026-11-15).
        let minimized = self
            .containers()
            .iter()
            .flat_map(|c| c.windows().iter().map(|w| w.hwnd))
            .filter(|hwnd| {
                !launcher.is_some_and(|t| t.hwnd == *hwnd)
                    && WindowsApi::is_iconic(*hwnd)
                    && !crate::HIDDEN_HWNDS.lock().contains(hwnd)
            })
            .collect::<Vec<_>>();
        let first_plan = launcher.and_then(|tile| tile.first_plan);
        if first_plan.is_some() && !minimized.is_empty() {
            eyre::bail!("first launcher tile would change minimized peer membership");
        }
        for hwnd in minimized {
            tracing::info!("dropping minimized window {hwnd} from the layout");
            let _ = self.remove_window(hwnd);
        }

        // make sure we are never holding on to empty containers
        self.containers_mut()
            .retain(|c| c.is_preselect() || !c.windows().is_empty());

        let container_padding = self
            .container_padding
            .or(self.globals.container_padding)
            .unwrap_or_default();
        let border_width = self.globals.border_width;
        let border_offset = self.globals.border_offset;
        let mut adjusted_work_area = self.layout_area();
        let constrained_resize = self.prepare_arrangement_resize(preserve_resize);

        if let Some(window_container_behaviour_rules) = &self.window_container_behaviour_rules {
            let mut updated_behaviour = None;
            for (threshold, behaviour) in window_container_behaviour_rules {
                if self.containers().len() >= *threshold {
                    updated_behaviour = Option::from(*behaviour);
                }
            }

            self.window_container_behaviour = updated_behaviour;
        }

        let managed_maximized_window = self.maximized_window.is_some();

        // windows are placed after the layout has been worked out, so that all of them can be
        // animated together on an overlay
        let mut moves: Vec<(Window, Rect, bool)> = vec![];
        let mut scrolling_overlay = false;

        if self.tile {
            if let Some(container) = &mut self.monocle_container {
                if let Some(window) = container.focused_window_mut() {
                    // Aether: Hyprland's fullscreen 0 covers the whole monitor, bars included (hypr::fullscreen_rect)
                    if let Some(rect) = crate::hypr::fullscreen_rect(window.hwnd) {
                        moves.push((*window, rect, true));
                    } else {
                        adjusted_work_area.add_padding(container_padding);
                        adjusted_work_area.add_padding(border_offset);
                        adjusted_work_area.add_padding(border_width);
                        moves.push((*window, adjusted_work_area, true));
                    }
                };
            } else if let Some(window) = &mut self.maximized_window {
                if first_plan.is_some() {
                    eyre::bail!("first launcher tile would change maximized visibility");
                }
                window.maximize();
            } else if !self.containers().is_empty() {
                let mut layouts = self.calculate_tiles(
                    adjusted_work_area,
                    container_padding,
                    projection.is_some() || first_plan.is_some(),
                    constrained_resize.as_deref().unwrap_or(&self.resize_dimensions),
                    first_plan.and_then(|plan| plan.split),
                );
                let should_remove_titlebars = REMOVE_TITLEBARS.load(Ordering::SeqCst);
                let no_titlebar = NO_TITLEBAR.lock().clone();
                let regex_identifiers = REGEX_IDENTIFIERS.lock().clone();

                // Aether: the scrolling layout puts the columns that are scrolled away outside the monitor. With more
                // than one monitor those would show up on the neighbouring screen, so they are hidden (parked like a
                // hidden workspace's windows) and shown again when they scroll back in
                let scrolling = matches!(self.layout, Layout::Default(DefaultLayout::Scrolling));

                // Capture the strip before either edge changes visibility. The
                // overlay owns pixels only; native placement stays in this turn.
                scrolling_overlay = scrolling && animate && launcher.is_none() && projection.is_none()
                    && self.animate_scroll(adjusted_work_area, &layouts, container_padding);

                let containers = self.containers_mut();

                for (i, container) in containers.iter_mut().enumerate() {
                    let window_count = container.windows().len();

                    if let Some(layout) = layouts.get(i)
                        && !Self::tile_is_visible(scrolling, adjusted_work_area, *layout)
                    {
                        if let Some(projection) = &mut projection {
                            projection.push(None);
                        }
                        if first_plan.is_some() {
                            eyre::bail!("first launcher tile would hide a scrolling window");
                        }
                        for window in container.windows() {
                            if launcher.is_some_and(|t| t.hwnd == window.hwnd) {
                                eyre::bail!("launcher tile outside visible layout");
                            }
                            let leaving = SCROLLED_AWAY.lock().insert(window.hwnd);
                            if scrolling_overlay && leaving {
                                crate::animation::workspace::scroll_visibility(window.hwnd, true, || window.hide());
                            } else {
                                window.hide();
                            }
                        }
                        continue;
                    }
                    for window in container.windows() {
                        if first_plan.is_some() {
                            if SCROLLED_AWAY.lock().contains(&window.hwnd) {
                                eyre::bail!("first launcher tile would restore a scrolling window");
                            }
                        } else if SCROLLED_AWAY.lock().remove(&window.hwnd) {
                            if let Some(target) = launcher.filter(|t| t.hwnd == window.hwnd) {
                                window.restore_for_workspace_owner(target.owner);
                            } else if scrolling_overlay {
                                crate::animation::workspace::scroll_visibility(window.hwnd, false, || window.restore());
                            } else {
                                window.restore();
                            }
                        }
                    }

                    if let Some(layout) = layouts.get_mut(i) {
                        Self::decorate_tile(
                            layout,
                            border_offset,
                            border_width,
                            container_padding,
                            window_count,
                        );
                        if let Some(projection) = &mut projection {
                            projection.push(Some(*layout));
                        }
                        for window in container.windows() {
                            if first_plan.is_none()
                                && !launcher.is_some_and(|t| t.hwnd == window.hwnd)
                                && container
                                    .focused_window()
                                    .is_some_and(|w| w.hwnd == window.hwnd)
                            {
                                let should_remove_titlebar_for_window = should_act(
                                    &window.title().unwrap_or_default(),
                                    &window.exe().unwrap_or_default(),
                                    &window.class().unwrap_or_default(),
                                    &window.path().unwrap_or_default(),
                                    &no_titlebar,
                                    &regex_identifiers,
                                )
                                .is_some();

                                if should_remove_titlebars && should_remove_titlebar_for_window {
                                    window.remove_title_bar()?;
                                } else if should_remove_titlebar_for_window {
                                    window.add_title_bar()?;
                                }

                                // If a window has been unmaximized via toggle-maximize, this block
                                // will make sure that it is unmaximized via restore_window
                                if window.is_maximized() && !managed_maximized_window {
                                    WindowsApi::restore_window(window.hwnd);
                                }
                            }
                            moves.push((*window, crate::hypr::actions::pseudo_rect(window.hwnd, *layout), false));
                        }
                    } else if let Some(projection) = &mut projection {
                        projection.push(None);
                    }
                }

                self.latest_layout = layouts;
            }
        }

        if let Some(plan) = first_plan {
            plan.moves.set(moves);
        } else if scrolling_overlay {
            for (window, rect, top) in moves {
                WindowsApi::position_window_without_waiting(window.hwnd, &rect, top)?;
            }
        } else if !moves.is_empty() || !crate::animation::PENDING_FLOATS.lock().is_empty() {
            let targets = moves
                .iter()
                .map(|(window, rect, top)| (window.hwnd, *rect, *top))
                .collect::<Vec<_>>();

            // when animated, the overlay places the real windows itself, once, near the end of
            // the animation, so that rapid layout changes don't make every app redraw each time
            if !animate || !crate::animation::workspace::windows_moving(self, &targets) {
                for (window, rect, top) in &moves {
                    if let Some(target) = launcher.filter(|t| t.hwnd == window.hwnd) {
                        if let Some(staged) = target.staged {
                            // Cross-display geometry was already read back. Do not
                            // risk a second target write after membership commits.
                            if staged != *rect {
                                eyre::bail!("launcher tile projection changed");
                            }
                        } else {
                            WindowsApi::launcher_position(
                                window.hwnd,
                                target.owner,
                                rect,
                                target.consent,
                            )?;
                        }
                    } else if animate {
                        window.set_position(rect, *top)?;
                    } else {
                        WindowsApi::position_window_when_changed(window.hwnd, rect, *top)?;
                    }
                }
            }
        }

        // Always make sure that the length of the resize dimensions vec is the same as the
        // number of layouts / containers. This should never actually truncate as the remove_window
        // function takes care of cleaning up resize dimensions when destroying empty containers
        let container_count = self.containers().len();

        // since monocle is a toggle, we never want to truncate the resize dimensions since it will
        // almost always be toggled off and the container will be reintegrated into layout
        //
        // without this check, if there are exactly two containers, when one is toggled to monocle
        // the resize dimensions will be truncated to len == 1, and when it is reintegrated, if it
        // had a resize adjustment before, that will have been lost
        if self.monocle_container.is_none() {
            self.resize_dimensions.resize(container_count, None);
        }

        Ok(true)
    }

    pub fn container_for_window(&self, hwnd: isize) -> Option<&Container> {
        self.containers().get(self.container_idx_for_window(hwnd)?)
    }

    /// If there is a container which holds the window with `hwnd` it will focus that container.
    /// This function will only emit a focus on the window if it isn't the focused window of that
    /// container already.
    pub fn focus_container_by_window(&mut self, hwnd: isize) -> eyre::Result<()> {
        let container_idx = self
            .container_idx_for_window(hwnd)
            .ok_or_eyre("there is no container/window")?;

        let container = self
            .containers_mut()
            .get_mut(container_idx)
            .ok_or_eyre("there is no container")?;

        let window_idx = container
            .idx_for_window(hwnd)
            .ok_or_eyre("there is no window")?;

        let mut should_load = false;

        if container.focused_window_idx() != window_idx {
            should_load = true
        }

        container.focus_window(window_idx);

        if should_load {
            container.load_focused_window();
        }

        self.focus_container(container_idx);

        Ok(())
    }

    pub fn container_idx_from_current_point(&self) -> Option<usize> {
        let point = WindowsApi::cursor_pos().ok()?;
        self.container_idx_from_point((point.x, point.y))
    }

    pub(crate) fn container_idx_from_point(&self, point: (i32, i32)) -> Option<usize> {
        let mut idx = None;
        for (i, _container) in self.containers().iter().enumerate() {
            if let Some(rect) = self.latest_layout.get(i)
                && rect.contains_point(point)
            {
                idx = Option::from(i);
            }
        }

        idx
    }

    pub fn hwnd_from_exe(&self, exe: &str) -> Option<isize> {
        for container in self.containers() {
            if let Some(hwnd) = container.hwnd_from_exe(exe) {
                return Option::from(hwnd);
            }
        }

        if let Some(window) = self.maximized_window
            && let Ok(window_exe) = window.exe()
            && exe == window_exe
        {
            return Option::from(window.hwnd);
        }

        if let Some(container) = &self.monocle_container
            && let Some(hwnd) = container.hwnd_from_exe(exe)
        {
            return Option::from(hwnd);
        }

        for window in self.floating_windows() {
            if let Ok(window_exe) = window.exe()
                && exe == window_exe
            {
                return Option::from(window.hwnd);
            }
        }

        None
    }

    pub fn location_from_exe(&self, exe: &str) -> Option<WorkspaceWindowLocation> {
        for (container_idx, container) in self.containers().iter().enumerate() {
            if let Some(window_idx) = container.idx_from_exe(exe) {
                return Some(WorkspaceWindowLocation::Container(
                    container_idx,
                    window_idx,
                ));
            }
        }

        if let Some(window) = self.maximized_window
            && let Ok(window_exe) = window.exe()
            && exe == window_exe
        {
            return Some(WorkspaceWindowLocation::Maximized);
        }

        if let Some(container) = &self.monocle_container
            && let Some(window_idx) = container.idx_from_exe(exe)
        {
            return Some(WorkspaceWindowLocation::Monocle(window_idx));
        }

        for (window_idx, window) in self.floating_windows().iter().enumerate() {
            if let Ok(window_exe) = window.exe()
                && exe == window_exe
            {
                return Some(WorkspaceWindowLocation::Floating(window_idx));
            }
        }

        None
    }

    pub fn contains_managed_window(&self, hwnd: isize) -> bool {
        for container in self.containers() {
            if container.contains_window(hwnd) {
                return true;
            }
        }

        if let Some(window) = self.maximized_window
            && hwnd == window.hwnd
        {
            return true;
        }

        if let Some(container) = &self.monocle_container
            && container.contains_window(hwnd)
        {
            return true;
        }

        false
    }

    pub fn is_focused_window_monocle_or_maximized(&self) -> eyre::Result<bool> {
        let hwnd = WindowsApi::foreground_window()?;
        if let Some(window) = self.maximized_window
            && hwnd == window.hwnd
        {
            return Ok(true);
        }

        if let Some(container) = &self.monocle_container
            && container.contains_window(hwnd)
        {
            return Ok(true);
        }

        Ok(false)
    }

    pub fn is_empty(&self) -> bool {
        self.containers().is_empty()
            && self.maximized_window.is_none()
            && self.monocle_container.is_none()
            && self.floating_windows().is_empty()
    }

    pub(crate) fn retire_numbered_workspace(&mut self) {
        // Keep the dense storage and its configured layout. Only session state
        // is reclaimed: stale overview input must not follow a reused number.
        self.cancel_preselect();
        self.drag_route_identity = Default::default();
        self.placement_identity = Default::default();
        self.latest_layout.clear();
        self.resize_dimensions.clear();
        self.monocle_container_restore_idx = None;
        self.maximized_window_restore_idx = None;
    }

    pub fn contains_window(&self, hwnd: isize) -> bool {
        for container in self.containers() {
            if container.contains_window(hwnd) {
                return true;
            }
        }

        if let Some(window) = self.maximized_window
            && hwnd == window.hwnd
        {
            return true;
        }

        if let Some(container) = &self.monocle_container
            && container.contains_window(hwnd)
        {
            return true;
        }

        for window in self.floating_windows() {
            if hwnd == window.hwnd {
                return true;
            }
        }

        false
    }

    pub fn promote_container(&mut self) -> eyre::Result<()> {
        let focused_idx = self.focused_container_idx();
        let container = self
            .containers_mut()
            .remove_respecting_locks(focused_idx)
            .ok_or_eyre("there is no container")?;

        let primary_idx = match &self.layout {
            Layout::Default(_) => 0,
            Layout::Custom(layout) => layout.first_container_idx(
                layout
                    .primary_idx()
                    .ok_or_eyre("this custom layout does not have a primary column")?,
            ),
        };

        let insertion_idx = self
            .containers_mut()
            .insert_respecting_locks(primary_idx, container);
        self.focus_container(insertion_idx);

        Ok(())
    }

    pub fn add_container_to_back(&mut self, container: Container) {
        self.containers_mut().push_back(container);
        self.focus_last_container();
    }

    pub fn add_container_to_front(&mut self, container: Container) {
        self.containers_mut().push_front(container);
        self.focus_first_container();
    }

    // this fn respects locked container indexes - we should use it for pretty much everything
    // except monocle and maximize toggles
    pub fn insert_container_at_idx(&mut self, idx: usize, container: Container) -> usize {
        let insertion_idx = self
            .containers_mut()
            .insert_respecting_locks(idx, container);

        if insertion_idx > self.resize_dimensions.len() {
            self.resize_dimensions.push(None);
        } else {
            self.resize_dimensions.insert(insertion_idx, None);
        }

        self.focus_container(insertion_idx);

        insertion_idx
    }

    // this fn respects locked container indexes - we should use it for pretty much everything
    // except monocle and maximize toggles
    pub fn remove_container_by_idx(&mut self, idx: usize) -> Option<Container> {
        let container = self.containers_mut().remove_respecting_locks(idx);

        if idx < self.resize_dimensions.len() {
            self.resize_dimensions.remove(idx);
        }

        container
    }

    pub fn container_idx_for_window(&self, hwnd: isize) -> Option<usize> {
        let mut idx = None;
        for (i, x) in self.containers().iter().enumerate() {
            if x.contains_window(hwnd) {
                idx = Option::from(i);
            }
        }

        idx
    }

    pub fn remove_window(&mut self, hwnd: isize) -> eyre::Result<()> {
        self.remove_window_with_visibility(hwnd, true)
    }

    pub(crate) fn remove_desktop_hidden_window(&mut self, hwnd: isize) -> eyre::Result<()> {
        self.remove_window_with_visibility(hwnd, false)
    }

    fn remove_window_with_visibility(&mut self, hwnd: isize, unmaximize: bool) -> eyre::Result<()> {
        border_manager::delete_border(hwnd);

        if self.floating_windows().iter().any(|w| w.hwnd == hwnd) {
            self.floating_windows_mut().retain(|w| w.hwnd != hwnd);
            return Ok(());
        }

        if let Some(container) = &mut self.monocle_container
            && let Some(window_idx) = container
                .windows()
                .iter()
                .position(|window| window.hwnd == hwnd)
        {
            container
                .remove_window_by_idx(window_idx)
                .ok_or_eyre("there is no window")?;

            if container.windows().is_empty() {
                self.monocle_container = None;
                self.monocle_container_restore_idx = None;
            }

            for c in self.containers() {
                c.restore();
            }

            return Ok(());
        }

        if let Some(window) = self.maximized_window
            && window.hwnd == hwnd
        {
            if unmaximize { window.unmaximize(); }
            self.maximized_window = None;
            self.maximized_window_restore_idx = None;
            return Ok(());
        }

        let container_idx = self
            .container_idx_for_window(hwnd)
            .ok_or_eyre("there is no window")?;

        let container = self
            .containers_mut()
            .get_mut(container_idx)
            .ok_or_eyre("there is no container")?;

        let window_idx = container
            .windows()
            .iter()
            .position(|window| window.hwnd == hwnd)
            .ok_or_eyre("there is no window")?;

        container
            .remove_window_by_idx(window_idx)
            .ok_or_eyre("there is no window")?;

        if container.windows().is_empty() {
            self.remove_container_by_idx(container_idx);
            self.focus_previous_container();
        } else {
            container.load_focused_window();
            if let Some(window) = container.focused_window() {
                window.focus(false)?;
            }
        }

        Ok(())
    }

    pub fn remove_focused_container(&mut self) -> Option<Container> {
        let focused_idx = self.focused_container_idx();
        let container = self.remove_container_by_idx(focused_idx);
        self.focus_previous_container();

        container
    }

    pub fn remove_container(&mut self, idx: usize) -> Option<Container> {
        let container = self.remove_container_by_idx(idx);
        self.focus_previous_container();

        container
    }

    pub fn preselect_container_idx(&mut self, insertion_idx: usize) {
        self.preselected_container_idx = Some(insertion_idx);
        self.insert_container_at_idx(insertion_idx, Container::preselect());
    }

    pub fn cancel_preselect(&mut self) {
        if let Some(idx) = self.preselected_container_idx {
            self.containers_mut().remove_respecting_locks(idx);
            self.preselected_container_idx = None;
        }
    }

    pub fn new_idx_for_direction(&self, direction: OperationDirection) -> Option<usize> {
        let len = NonZeroUsize::new(self.containers().len())?;

        direction.destination(
            self.layout.as_boxed_direction().as_ref(),
            self.layout_flip,
            self.focused_container_idx(),
            len,
            self.layout_options,
        )
    }

    pub fn new_idx_for_cycle_direction(&self, direction: CycleDirection) -> Option<usize> {
        Option::from(direction.next_idx(
            self.focused_container_idx(),
            NonZeroUsize::new(self.containers().len())?,
        ))
    }

    // this is what we use for stacking
    pub fn move_window_to_container(&mut self, target_container_idx: usize) -> eyre::Result<()> {
        let focused_idx = self.focused_container_idx();
        if target_container_idx >= self.containers().len() {
            color_eyre::eyre::bail!("there is no target container");
        }
        if focused_idx == target_container_idx {
            return Ok(());
        }

        let container = self
            .focused_container_mut()
            .ok_or_eyre("there is no container")?;

        let window = container
            .remove_focused_window()
            .ok_or_eyre("there is no window")?;

        // This is a little messy
        let adjusted_target_container_index = if container.windows().is_empty() {
            self.remove_container_by_idx(focused_idx);

            if focused_idx < target_container_idx {
                target_container_idx.saturating_sub(1)
            } else {
                target_container_idx
            }
        } else {
            container.load_focused_window();
            target_container_idx
        };

        let target_container = self
            .containers_mut()
            .get_mut(adjusted_target_container_index)
            .ok_or_eyre("there is no container")?;

        target_container.add_window(window);

        self.focus_container(adjusted_target_container_index);
        self.focused_container_mut()
            .ok_or_eyre("there is no container")?
            .load_focused_window();

        Ok(())
    }

    pub fn new_container_for_focused_window(&mut self) -> eyre::Result<()> {
        let focused_container_idx = self.focused_container_idx();

        let container = self
            .focused_container_mut()
            .ok_or_eyre("there is no container")?;

        let window = container
            .remove_focused_window()
            .ok_or_eyre("there is no window")?;

        if container.windows().is_empty() {
            self.remove_container_by_idx(focused_container_idx);
        } else {
            container.load_focused_window();
        }

        self.new_container_for_window(window);

        let mut container = Container::default();
        container.add_window(window);
        Ok(())
    }

    pub fn new_container_for_floating_window(&mut self) -> eyre::Result<()> {
        let focused_idx = self.focused_container_idx();
        let window = self
            .remove_focused_floating_window()
            .ok_or_eyre("there is no floating window")?;

        let mut container = Container::default();
        container.add_window(window);

        self.insert_container_at_idx(focused_idx, container);

        Ok(())
    }

    pub fn new_container_for_window(&mut self, window: Window) {
        let split = self.measure_new_tile();
        let _ = self.insert_new_tile(window, split, false);
    }

    fn measure_new_tile(&self) -> NewTile {
        if let Some(idx) = self.preselected_container_idx {
            return NewTile::Preselected(idx);
        }
        if self.containers().is_empty() {
            return NewTile::First;
        }
        // Aether: like Hyprland's dwindle, the new window splits the window under the mouse (else the focused
        // one) and goes on the side the mouse is on - left / right, or top / bottom for a tall window
        let target = self
            .container_idx_from_current_point()
            .unwrap_or_else(|| self.focused_container_idx());
        // the side: the edge of the hovered tile the mouse is nearest to (Hyprland's smart_split), so a window can
        // go above, below, left or right of any window - e.g. top-left = hover the top-left window's top edge
        let rect = self.latest_layout.get(target).copied();
        let (side_by_side, before) = match (rect, WindowsApi::cursor_pos().ok()) {
            (Some(r), Some(p)) if r.right > 0 && r.bottom > 0 => {
                let dx = (p.x - (r.left + r.right / 2)) as f32 / r.right as f32;
                let dy = (p.y - (r.top + r.bottom / 2)) as f32 / r.bottom as f32;
                if dx.abs() >= dy.abs() { (true, dx < 0.0) } else { (false, dy < 0.0) }
            }
            (Some(r), _) => (r.right >= r.bottom, false),
            _ => (true, false),
        };
        let before = match crate::animation::FORCE_SPLIT.load(std::sync::atomic::Ordering::Relaxed) {
            1 => true,
            2 => false,
            _ => before,
        };
        NewTile::Split { target, side_by_side, before }
    }

    fn insert_new_tile(
        &mut self,
        window: Window,
        measured: NewTile,
        staged: bool,
    ) -> Option<crate::dwindle_tree::PreparedSplit> {
        let mut pending_tree = None;
        let next_idx = match measured {
            NewTile::Preselected(next) => {
                self.preselected_container_idx = None;
                self.remove_container_by_idx(next);
                next
            }
            NewTile::First => 0,
            NewTile::Split { target, side_by_side, before } => {
                let next = if before { target } else { target + 1 };
                let dwindle = matches!(self.layout, Layout::Default(DefaultLayout::BSP))
                    .then(|| self.layout_options.and_then(|o| o.dwindle))
                    .flatten();
                if let Some(d) = dwindle {
                    pending_tree = Some((
                        self.containers().iter().map(|c| c.id.clone()).collect::<Vec<_>>(),
                        self.containers()[target].id.clone(),
                        side_by_side,
                        before,
                        d,
                    ));
                }
                // Aether: several windows opened quickly arrive before the retile that refreshes latest_layout, so the
                // second one looked up the mouse in a stale layout (wrong tile, indices shifted) - "only works once".
                // Split the target's rect here right away, so the next new window already sees this one's tile.
                if let Some(r) = self.latest_layout.get(target).copied() {
                    let (keep, new) = if side_by_side {
                        let half = r.right / 2;
                        let left = Rect { left: r.left, top: r.top, right: half, bottom: r.bottom };
                        let right = Rect { left: r.left + half, top: r.top, right: r.right - half, bottom: r.bottom };
                        if before { (right, left) } else { (left, right) }
                    } else {
                        let half = r.bottom / 2;
                        let top = Rect { left: r.left, top: r.top, right: r.right, bottom: half };
                        let bottom = Rect { left: r.left, top: r.top + half, right: r.right, bottom: r.bottom - half };
                        if before { (bottom, top) } else { (top, bottom) }
                    };
                    self.latest_layout[target] = keep;
                    let at = next.min(self.latest_layout.len());
                    self.latest_layout.insert(at, new);
                }
                next
            }
        };

        let mut container = Container::default();
        container.add_window(window);
        let new_id = container.id.clone();
        self.insert_container_at_idx(next_idx, container);

        if let Some((before_ids, target_id, side_by_side, new_first, d)) = pending_tree {
            let after: Vec<String> = self.containers().iter().map(|c| c.id.clone()).collect();
            if staged {
                return crate::dwindle_tree::prepare_split(&before_ids, &after, &target_id, &new_id, side_by_side, new_first, d.flips, &d.ratios);
            }
            crate::dwindle_tree::insert(&before_ids, &after, &target_id, &new_id, side_by_side, new_first, d.flips, &d.ratios);
        }
        None
    }

    /// Set a window rule's state without acting on the focused container or foreground HWND.
    pub(crate) fn set_rule_floating(
        &mut self,
        hwnd: isize,
        floating: bool,
        visible: bool,
        mut restore: impl FnMut(Window),
    ) -> Option<Window> {
        if self.monocle_container.is_some() || self.maximized_window.is_some() {
            return None;
        }
        let previous_tile = self.focused_container().and_then(|c| c.focused_window()).copied();
        let window = if floating {
            let idx = self.container_idx_for_window(hwnd)?;
            let container = self.containers_mut().get_mut(idx)?;
            let window_idx = container.idx_for_window(hwnd)?;
            let previous = container.focused_window().copied();
            let window = container.remove_window_by_idx(window_idx)?;
            if container.windows().is_empty() {
                self.remove_container_by_idx(idx);
            } else if let Some(previous_idx) = previous.and_then(|w| container.idx_for_window(w.hwnd)) {
                container.focus_window(previous_idx);
            } else if visible && let Some(successor) = container.focused_window().copied() {
                restore(successor);
            }
            self.floating_windows_mut().push_back(window);
            if visible {
                restore(window);
            }
            window
        } else {
            let idx = self.floating_windows().iter().position(|w| w.hwnd == hwnd)?;
            let window = self.floating_windows_mut().remove(idx)?;
            let mut container = Container::default();
            container.add_window(window);
            self.insert_container_at_idx(self.focused_container_idx(), container);
            window
        };
        if let Some(idx) = previous_tile.and_then(|w| self.container_idx_for_window(w.hwnd)) {
            self.focus_container(idx);
        } else if !self.containers().is_empty() {
            self.focus_container(self.focused_container_idx().min(self.containers().len() - 1));
        }
        Some(window)
    }

    pub fn new_floating_window(&mut self) -> eyre::Result<()> {
        let window = if let Some(maximized_window) = self.maximized_window {
            let window = maximized_window;
            self.maximized_window = None;
            self.maximized_window_restore_idx = None;
            window
        } else if let Some(monocle_container) = &mut self.monocle_container {
            let window = monocle_container
                .remove_focused_window()
                .ok_or_eyre("there is no window")?;

            if monocle_container.windows().is_empty() {
                self.monocle_container = None;
                self.monocle_container_restore_idx = None;
            } else {
                monocle_container.load_focused_window();
            }

            window
        } else {
            let focused_idx = self.focused_container_idx();

            let container = self
                .focused_container_mut()
                .ok_or_eyre("there is no container")?;

            let window = container
                .remove_focused_window()
                .ok_or_eyre("there is no window")?;

            if container.windows().is_empty() {
                self.remove_container_by_idx(focused_idx);

                if focused_idx == self.containers().len() {
                    self.focus_container(focused_idx.saturating_sub(1));
                }
            } else {
                container.load_focused_window();
            }

            window
        };

        self.floating_windows_mut().push_back(window);

        Ok(())
    }

    fn constrain_arrangement_resize(&mut self, preserve_resize: bool) -> Option<Vec<Option<Rect>>> {
        // A display default can select a layout with different resize axes.
        // Constrain this arrangement without losing the workspace's saved deltas.
        let saved = (preserve_resize || matches!(self.layout_source,
            crate::hypr::display_layout::WorkspaceLayoutSource::DisplayDefault { .. }))
            .then(|| self.resize_dimensions.clone());
        self.enforce_resize_constraints();
        saved.map(|saved| std::mem::replace(&mut self.resize_dimensions, saved))
    }

    fn enforce_resize_constraints(&mut self) {
        match self.layout {
            Layout::Default(DefaultLayout::BSP) => self.enforce_resize_constraints_for_bsp(),
            Layout::Default(DefaultLayout::Columns) => self.enforce_resize_for_columns(),
            Layout::Default(DefaultLayout::Rows) => self.enforce_resize_for_rows(),
            Layout::Default(DefaultLayout::VerticalStack) => {
                self.enforce_resize_for_vertical_stack();
            }
            Layout::Default(DefaultLayout::RightMainVerticalStack) => {
                self.enforce_resize_for_right_vertical_stack();
            }
            Layout::Default(DefaultLayout::HorizontalStack) => {
                self.enforce_resize_for_horizontal_stack();
            }
            Layout::Default(DefaultLayout::UltrawideVerticalStack) => {
                self.enforce_resize_for_ultrawide();
            }
            Layout::Default(DefaultLayout::Scrolling) => {
                self.enforce_resize_for_scrolling();
            }
            _ => self.enforce_no_resize(),
        }
    }

    fn enforce_resize_constraints_for_bsp(&mut self) {
        for (i, rect) in self.resize_dimensions.iter_mut().enumerate() {
            if let Some(rect) = rect {
                // Even containers can't be resized to the bottom
                if i % 2 == 0 {
                    rect.bottom = 0;
                    // Odd containers can't be resized to the right
                } else {
                    rect.right = 0;
                }
            }
        }

        // The first container can never be resized to the left or the top
        if let Some(Some(first)) = self.resize_dimensions.first_mut() {
            first.top = 0;
            first.left = 0;
        }

        // The last container can never be resized to the bottom or the right
        if let Some(Some(last)) = self.resize_dimensions.last_mut() {
            last.bottom = 0;
            last.right = 0;
        }
    }

    fn enforce_resize_for_columns(&mut self) {
        let resize_dimensions = &mut self.resize_dimensions;
        match resize_dimensions.len() {
            0 | 1 => self.enforce_no_resize(),
            _ => {
                let len = resize_dimensions.len();
                for (i, rect) in resize_dimensions.iter_mut().enumerate() {
                    if let Some(rect) = rect {
                        rect.top = 0;
                        rect.bottom = 0;

                        if i == 0 {
                            rect.left = 0;
                        }
                        if i == len - 1 {
                            rect.right = 0;
                        }
                    }
                }
            }
        }
    }

    fn enforce_resize_for_rows(&mut self) {
        let resize_dimensions = &mut self.resize_dimensions;
        match resize_dimensions.len() {
            0 | 1 => self.enforce_no_resize(),
            _ => {
                let len = resize_dimensions.len();
                for (i, rect) in resize_dimensions.iter_mut().enumerate() {
                    if let Some(rect) = rect {
                        rect.left = 0;
                        rect.right = 0;

                        if i == 0 {
                            rect.top = 0;
                        }
                        if i == len - 1 {
                            rect.bottom = 0;
                        }
                    }
                }
            }
        }
    }

    fn enforce_resize_for_vertical_stack(&mut self) {
        let resize_dimensions = &mut self.resize_dimensions;
        match resize_dimensions.len() {
            // Single window can not be resized at all
            0 | 1 => self.enforce_no_resize(),
            _ => {
                // Zero is actually on the left
                if let Some(left) = resize_dimensions[0].as_mut() {
                    left.top = 0;
                    left.bottom = 0;
                    left.left = 0;
                }

                // Handle stack on the right
                let stack_size = resize_dimensions[1..].len();
                for (i, rect) in resize_dimensions[1..].iter_mut().enumerate() {
                    if let Some(rect) = rect {
                        // No containers can resize to the right
                        rect.right = 0;

                        // First container in stack cant resize up
                        if i == 0 {
                            rect.top = 0;
                        } else if i == stack_size - 1 {
                            // Last cant be resized to the bottom
                            rect.bottom = 0;
                        }
                    }
                }
            }
        }
    }

    fn enforce_resize_for_right_vertical_stack(&mut self) {
        let resize_dimensions = &mut self.resize_dimensions;
        match resize_dimensions.len() {
            // Single window can not be resized at all
            0 | 1 => self.enforce_no_resize(),
            _ => {
                // Zero is actually on the right
                if let Some(left) = resize_dimensions[1].as_mut() {
                    left.top = 0;
                    left.bottom = 0;
                    left.right = 0;
                }

                // Handle stack on the right
                let stack_size = resize_dimensions[1..].len();
                for (i, rect) in resize_dimensions[1..].iter_mut().enumerate() {
                    if let Some(rect) = rect {
                        // No containers can resize to the left
                        rect.left = 0;

                        // First container in stack cant resize up
                        if i == 0 {
                            rect.top = 0;
                        } else if i == stack_size - 1 {
                            // Last cant be resized to the bottom
                            rect.bottom = 0;
                        }
                    }
                }
            }
        }
    }

    fn enforce_resize_for_horizontal_stack(&mut self) {
        let resize_dimensions = &mut self.resize_dimensions;
        match resize_dimensions.len() {
            0 | 1 => self.enforce_no_resize(),
            _ => {
                if let Some(left) = resize_dimensions[0].as_mut() {
                    left.top = 0;
                    left.left = 0;
                    left.right = 0;
                }

                let stack_size = resize_dimensions[1..].len();
                for (i, rect) in resize_dimensions[1..].iter_mut().enumerate() {
                    if let Some(rect) = rect {
                        rect.bottom = 0;

                        if i == 0 {
                            rect.left = 0;
                        }
                        if i == stack_size - 1 {
                            rect.right = 0;
                        }
                    }
                }
            }
        }
    }

    fn enforce_resize_for_ultrawide(&mut self) {
        let resize_dimensions = &mut self.resize_dimensions;
        match resize_dimensions.len() {
            // Single window can not be resized at all
            0 | 1 => self.enforce_no_resize(),
            // Two windows can only be resized in the middle
            2 => {
                // Zero is actually on the right
                if let Some(right) = resize_dimensions[0].as_mut() {
                    right.top = 0;
                    right.bottom = 0;
                    right.right = 0;
                }

                // One is on the left
                if let Some(left) = resize_dimensions[1].as_mut() {
                    left.top = 0;
                    left.bottom = 0;
                    left.left = 0;
                }
            }
            // Three or more windows means 0 is in center, 1 is at the left, 2.. are a vertical
            // stack on the right
            _ => {
                // Central can be resized left or right
                if let Some(right) = resize_dimensions[0].as_mut() {
                    right.top = 0;
                    right.bottom = 0;
                }

                // Left one can only be resized to the right
                if let Some(left) = resize_dimensions[1].as_mut() {
                    left.top = 0;
                    left.bottom = 0;
                    left.left = 0;
                }

                // Handle stack on the right
                let stack_size = resize_dimensions[2..].len();
                for (i, rect) in resize_dimensions[2..].iter_mut().enumerate() {
                    if let Some(rect) = rect {
                        // No containers can resize to the right
                        rect.right = 0;

                        // First container in stack cant resize up
                        if i == 0 {
                            rect.top = 0;
                        } else if i == stack_size - 1 {
                            // Last cant be resized to the bottom
                            rect.bottom = 0;
                        }
                    }
                }
            }
        }
    }

    fn enforce_resize_for_scrolling(&mut self) {
        let resize_dimensions = &mut self.resize_dimensions;
        match resize_dimensions.len() {
            0 | 1 => self.enforce_no_resize(),
            _ => {
                let len = resize_dimensions.len();

                for (i, rect) in resize_dimensions.iter_mut().enumerate() {
                    if let Some(rect) = rect {
                        rect.top = 0;
                        rect.bottom = 0;

                        if i == 0 {
                            rect.left = 0;
                        } else if i == len - 1 {
                            rect.right = 0;
                        }
                    }
                }
            }
        }
    }
    fn enforce_no_resize(&mut self) {
        for rect in self.resize_dimensions.iter_mut().flatten() {
            rect.left = 0;
            rect.right = 0;
            rect.top = 0;
            rect.bottom = 0;
        }
    }

    pub fn new_monocle_container(&mut self) -> eyre::Result<()> {
        let focused_idx = self.focused_container_idx();

        // we shouldn't use remove_container_by_idx here because it doesn't make sense for
        // monocle and maximized toggles which take over the whole screen before being reinserted
        // at the same index to respect locked container indexes
        let container = self
            .containers_mut()
            .remove(focused_idx)
            .ok_or_eyre("there is no container")?;

        // We don't remove any resize adjustments for a monocle, because when this container is
        // inevitably reintegrated, it would be weird if it doesn't go back to the dimensions
        // it had before

        self.monocle_container = Option::from(container);
        self.monocle_container_restore_idx = Option::from(focused_idx);
        self.focus_previous_container();

        self.monocle_container
            .as_mut()
            .ok_or_eyre("there is no monocle container")?
            .load_focused_window();

        Ok(())
    }

    pub fn reintegrate_monocle_container(&mut self) -> eyre::Result<()> {
        let restore_idx = self
            .monocle_container_restore_idx
            .ok_or_eyre("there is no monocle restore index")?;

        let container = self
            .monocle_container
            .as_ref()
            .ok_or_eyre("there is no monocle container")?;

        let container = container.clone();
        if restore_idx >= self.containers().len() {
            self.containers_mut()
                .resize(restore_idx, Container::default());
        }

        // we shouldn't use insert_container_at_index here because it doesn't make sense for
        // monocle and maximized toggles which take over the whole screen before being reinserted
        // at the same index to respect locked container indexes
        self.containers_mut().insert(restore_idx, container);
        self.focus_container(restore_idx);
        self.focused_container_mut()
            .ok_or_eyre("there is no container")?
            .load_focused_window();

        self.monocle_container = None;
        self.monocle_container_restore_idx = None;

        Ok(())
    }

    pub fn cycle_monocle_container(&mut self, direction: CycleDirection) -> eyre::Result<()> {
        if self.containers().is_empty() {
            return Ok(());
        }

        self.reintegrate_monocle_container()?;

        let new_idx = self
            .new_idx_for_cycle_direction(direction)
            .ok_or_eyre("there is no container to cycle monocle to")?;

        self.focus_container(new_idx);
        self.new_monocle_container()?;

        Ok(())
    }

    pub fn new_maximized_window(&mut self) -> eyre::Result<()> {
        let focused_idx = self.focused_container_idx();

        if matches!(self.layer, WorkspaceLayer::Floating) {
            let floating_window_idx = self.focused_floating_window_idx();
            let floating_window = self.floating_windows_mut().remove(floating_window_idx);
            self.maximized_window = floating_window;
            self.maximized_window_restore_idx = Option::from(focused_idx);
            if let Some(window) = self.maximized_window {
                window.maximize();
            }

            return Ok(());
        }

        let monocle_restore_idx = self.monocle_container_restore_idx;
        if let Some(monocle_container) = &mut self.monocle_container {
            let window = monocle_container
                .remove_focused_window()
                .ok_or_eyre("there is no window")?;

            if monocle_container.windows().is_empty() {
                self.monocle_container = None;
                self.monocle_container_restore_idx = None;
            } else {
                monocle_container.load_focused_window();
            }

            self.maximized_window = Option::from(window);
            self.maximized_window_restore_idx = monocle_restore_idx;
            if let Some(window) = self.maximized_window {
                window.maximize();
            }

            return Ok(());
        }

        let container = self
            .focused_container_mut()
            .ok_or_eyre("there is no container")?;

        let window = container
            .remove_focused_window()
            .ok_or_eyre("there is no window")?;

        if container.windows().is_empty() {
            // we shouldn't use remove_container_by_idx here because it doesn't make sense for
            // monocle and maximized toggles which take over the whole screen before being reinserted
            // at the same index to respect locked container indexes
            self.containers_mut().remove(focused_idx);
            if self.resize_dimensions.get(focused_idx).is_some() {
                self.resize_dimensions.remove(focused_idx);
            }
        } else {
            container.load_focused_window();
        }

        self.maximized_window = Option::from(window);
        self.maximized_window_restore_idx = Option::from(focused_idx);

        if let Some(window) = self.maximized_window {
            window.maximize();
        }

        self.focus_previous_container();

        Ok(())
    }

    pub fn reintegrate_maximized_window(&mut self) -> eyre::Result<()> {
        let restore_idx = self
            .maximized_window_restore_idx
            .ok_or_eyre("there is no monocle restore index")?;

        let window = self
            .maximized_window
            .as_ref()
            .ok_or_eyre("there is no monocle container")?;

        let window = *window;
        if !self.containers().is_empty() && restore_idx > self.containers().len().saturating_sub(1)
        {
            self.containers_mut()
                .resize(restore_idx, Container::default());
        }

        let mut container = Container::default();
        container.windows_mut().push_back(window);

        // we shouldn't use insert_container_at_index here because it doesn't make sense for
        // monocle and maximized toggles which take over the whole screen before being reinserted
        // at the same index to respect locked container indexes
        self.containers_mut().insert(restore_idx, container);
        self.focus_container(restore_idx);

        self.focused_container_mut()
            .ok_or_eyre("there is no container")?
            .load_focused_window();

        self.maximized_window = None;
        self.maximized_window_restore_idx = None;

        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub fn focus_container(&mut self, idx: usize) {
        tracing::info!("focusing container");

        self.containers.focus(idx);
    }

    pub fn swap_containers(&mut self, i: usize, j: usize) {
        self.containers.elements_mut().swap_respecting_locks(i, j);
        self.focus_container(j);
    }

    pub fn remove_focused_floating_window(&mut self) -> Option<Window> {
        let hwnd = WindowsApi::foreground_window().ok()?;

        let mut idx = None;
        for (i, window) in self.floating_windows().iter().enumerate() {
            if hwnd == window.hwnd {
                idx = Option::from(i);
            }
        }

        match idx {
            None => None,
            Some(idx) => {
                if self.floating_windows().get(idx).is_some() {
                    self.floating_windows_mut().remove(idx)
                } else {
                    None
                }
            }
        }
    }

    pub(crate) fn member_windows(&self) -> impl Iterator<Item = Window> + '_ {
        self.floating_windows().iter().copied()
            .chain(self.containers().iter().flat_map(|c| c.windows().iter().copied()))
            .chain(self.maximized_window)
            .chain(self.monocle_container.iter().flat_map(|c| c.windows().iter().copied()))
    }

    pub fn visible_windows(&self) -> Vec<Option<&Window>> {
        let mut vec = vec![];

        vec.push(self.maximized_window.as_ref());

        if let Some(monocle) = &self.monocle_container {
            vec.push(monocle.focused_window());
        }

        for container in self.containers() {
            vec.push(container.focused_window());
        }

        for window in self.floating_windows() {
            vec.push(Some(window));
        }

        vec
    }

    pub fn visible_window_details(&self) -> Vec<WindowDetails> {
        let mut vec: Vec<WindowDetails> = vec![];

        if let Some(maximized) = self.maximized_window
            && let Ok(details) = (maximized).try_into()
        {
            vec.push(details);
        }

        if let Some(monocle) = &self.monocle_container
            && let Some(focused) = monocle.focused_window()
            && let Ok(details) = (*focused).try_into()
        {
            vec.push(details);
        }

        for container in self.containers() {
            if let Some(focused) = container.focused_window()
                && let Ok(details) = (*focused).try_into()
            {
                vec.push(details);
            }
        }

        for window in self.floating_windows() {
            if let Ok(details) = (*window).try_into() {
                vec.push(details);
            }
        }

        vec
    }

    pub fn focus_previous_container(&mut self) {
        let focused_idx = self.focused_container_idx();
        self.focus_container(focused_idx.saturating_sub(1));
    }

    fn focus_last_container(&mut self) {
        self.focus_container(self.containers().len().saturating_sub(1));
    }

    fn focus_first_container(&mut self) {
        self.focus_container(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Window;
    use crate::container::Container;
    use std::collections::HashMap;

    #[test]
    fn scrolling_columns_slide_whole_tiles_with_decorated_history() {
        for width in [1000, 1001, 1002] {
            let area = Rect { left: -1213, top: 27, right: width, bottom: 700 };
            let mut ws = Workspace {
                layout: Layout::Default(DefaultLayout::Scrolling),
                display_scrolling_columns: Some(3),
                container_padding: Some(7),
                workspace_padding: Some(0),
                ..Default::default()
            };
            ws.globals.work_area = area;
            ws.globals.border_offset = 3;
            ws.globals.border_width = 6;
            for _ in 0..5 {
                ws.add_container_to_back(Container::default());
            }
            for (focus, first) in [(0, 0), (2, 0), (3, 1), (3, 1), (4, 2), (2, 2), (1, 1), (0, 0)] {
                ws.focus_container(focus);
                let projection = ws.project_tiles();
                let mut tiles = ws.calculate_tiles(area, 7, false, &[], None);
                let mut visible = Vec::new();
                for (i, tile) in tiles.iter_mut().enumerate() {
                    if Workspace::tile_is_visible(true, area, *tile) {
                        visible.push(i);
                        Workspace::decorate_tile(tile, 3, 6, 7, 0);
                        assert_eq!(projection[i], Some(*tile));
                        if let Some(last) = ws.latest_layout.get(i)
                            && Workspace::tile_is_visible(true, area, *last)
                        {
                            assert_eq!(tile.right, last.right);
                        }
                    } else {
                        assert_eq!(projection[i], None);
                    }
                }
                assert_eq!(visible, [first, first + 1, first + 2]);
                assert_eq!(tiles[first].left, area.left + 16);
                let end = tiles[first + 2];
                assert_eq!(end.left + end.right, area.left + width - 16);
                ws.latest_layout = tiles;
            }
        }
    }

    #[test]
    fn test_locked_containers_with_new_window() {
        let mut ws = Workspace::default();

        let mut state = HashMap::new();

        // add 4 containers
        for i in 0..4 {
            let mut container = Container::default();
            if i == 3 {
                container.locked = true; // set index 3 locked
            }
            state.insert(i, container.id.to_string());
            ws.add_container_to_back(container);
        }
        assert_eq!(ws.containers().len(), 4);

        // focus container at index 2
        ws.focus_container(2);

        // simulate a new window being launched on this workspace
        ws.new_container_for_window(Window::from(123));

        // new length should be 5, with the focus on the new window at index 4
        assert_eq!(ws.containers().len(), 5);
        assert_eq!(ws.focused_container_idx(), 4);
        assert_eq!(
            ws.focused_container()
                .unwrap()
                .focused_window()
                .unwrap()
                .hwnd,
            123
        );

        // when inserting a new container at index 0, index 3's container should not change
        ws.focus_container(0);
        ws.new_container_for_window(Window::from(234));
        assert_eq!(
            ws.containers()[3].id.to_string(),
            state.get(&3).unwrap().to_string()
        );
    }

    #[test]
    fn test_locked_containers_remove_window() {
        let mut ws = Workspace::default();

        // add 4 containers
        for i in 0..4 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            if i == 1 {
                container.locked = true;
            }
            ws.add_container_to_back(container);
        }
        assert_eq!(ws.containers().len(), 4);

        ws.remove_window(0).unwrap();
        assert_eq!(ws.containers()[0].focused_window().unwrap().hwnd, 2);
        // index 1 should still be the same
        assert_eq!(ws.containers()[1].focused_window().unwrap().hwnd, 1);
        assert_eq!(ws.containers()[2].focused_window().unwrap().hwnd, 3);
    }

    #[test]
    fn test_locked_containers_toggle_float() {
        let mut ws = Workspace::default();

        // add 4 containers
        for i in 0..4 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            if i == 1 {
                container.locked = true;
            }
            ws.add_container_to_back(container);
        }
        assert_eq!(ws.containers().len(), 4);

        // set index 0 focused
        ws.focus_container(0);

        // float index 0
        ws.new_floating_window().unwrap();

        assert_eq!(ws.containers()[0].focused_window().unwrap().hwnd, 2);
        // index 1 should still be the same
        assert_eq!(ws.containers()[1].focused_window().unwrap().hwnd, 1);
        assert_eq!(ws.containers()[2].focused_window().unwrap().hwnd, 3);

        // unfloat - have to do this semi-manually becuase of calls to WindowsApi in
        // new_container_for_floating_window which usually handles unfloating
        let window = ws.floating_windows_mut().pop_back().unwrap();
        let mut container = Container::default();
        container.add_window(window);
        ws.insert_container_at_idx(ws.focused_container_idx(), container);

        // all indexes should be at their original position
        for i in 0..4 {
            assert_eq!(
                ws.containers()[i].focused_window().unwrap().hwnd,
                i as isize
            );
        }
    }

    #[test]
    fn test_locked_containers_stack() {
        let mut ws = Workspace::default();

        // add 6 containers
        for i in 0..6 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            if i == 4 {
                container.locked = true;
            }
            ws.add_container_to_back(container);
        }
        assert_eq!(ws.containers().len(), 6);

        // set index 3 focused
        ws.focus_container(3);

        // stack index 3 on top of index 2
        ws.move_window_to_container(2).unwrap();

        assert_eq!(ws.containers()[0].focused_window().unwrap().hwnd, 0);
        assert_eq!(ws.containers()[1].focused_window().unwrap().hwnd, 1);
        assert_eq!(ws.containers()[2].windows().len(), 2);
        assert_eq!(ws.containers()[3].focused_window().unwrap().hwnd, 5);
        // index 4 should still be the same
        assert_eq!(ws.containers()[4].focused_window().unwrap().hwnd, 4);

        // unstack
        ws.new_container_for_focused_window().unwrap();

        // all indexes should be at their original position
        for i in 0..6 {
            assert_eq!(
                ws.containers()[i].focused_window().unwrap().hwnd,
                i as isize
            )
        }
    }

    #[test]
    fn test_contains_window() {
        // Create default workspace
        let mut workspace = Workspace::default();

        // Add a window to the container
        let mut container = Container::default();
        container.windows_mut().push_back(Window::from(0));

        // Add container
        workspace.add_container_to_back(container);

        // Should be true
        assert!(workspace.contains_window(0));

        // Should be false
        assert!(!workspace.is_empty())
    }

    #[test]
    fn test_add_container_to_back() {
        let mut workspace = Workspace::default();

        {
            // Container with 3 windows
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_back(container);
        }

        {
            // Container with 1 window
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(1));
            workspace.add_container_to_back(container);
        }
        // Should have 2 containers
        assert_eq!(workspace.containers().len(), 2);

        // Get focused container. Should be the index of the last container added
        let container = workspace.focused_container_mut().unwrap();

        // Should be focused on the container with 1 window
        assert_eq!(container.windows().len(), 1);
    }

    #[test]
    fn test_add_container_to_front() {
        let mut workspace = Workspace::default();

        {
            // Container with 1 window
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(1));
            workspace.add_container_to_front(container);
        }

        {
            // Container with 3 windows
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_front(container);
        }
        // Should have 2 containers
        assert_eq!(workspace.containers().len(), 2);

        // Get focused container. Should be the index of the last container added
        let container = workspace.focused_container_mut().unwrap();

        // Should be focused on the container with 3 windows
        assert_eq!(container.windows().len(), 3);
    }

    #[test]
    fn test_remove_non_existent_window() {
        let mut workspace = Workspace::default();

        {
            // Add a container with one window
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(1));
            workspace.add_container_to_back(container);
        }

        // Attempt to remove a non-existent window
        let result = workspace.remove_window(2);

        // Should return an error
        assert!(
            result.is_err(),
            "Expected an error when removing a non-existent window"
        );

        // Get focused container. Should be the index of the last container added
        let container = workspace.focused_container_mut().unwrap();

        // Should still have 1 window
        assert_eq!(container.windows().len(), 1);
    }

    #[test]
    fn test_remove_focused_container() {
        let mut workspace = Workspace::default();

        {
            // Container with 1 window
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(1));
            workspace.add_container_to_back(container);
        }

        {
            // Container with 1 window
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(1));
            workspace.add_container_to_back(container);
        }
        // Should have 2 containers
        assert_eq!(workspace.containers().len(), 2);

        // Should be focused on the container at index 1
        assert_eq!(workspace.focused_container_idx(), 1);

        // Store the container at index 1 before removal
        let container_to_remove = workspace.containers().get(1).cloned();
        workspace.remove_focused_container();

        // Should only have 1 container
        assert_eq!(workspace.containers().len(), 1);

        // Should be focused on the container at index 0
        assert_eq!(workspace.focused_container_idx(), 0);

        // Ensure the container at index 1 before removal is no longer present
        assert!(container_to_remove.is_some());
        assert!(
            !workspace
                .containers()
                .contains(&container_to_remove.unwrap())
        );
    }

    #[test]
    fn test_insert_container_at_idx() {
        let mut workspace = Workspace::default();

        for i in 0..4 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            workspace.add_container_to_back(container);
        }

        // Should have 4 containers
        assert_eq!(workspace.containers().len(), 4);

        // Should be focused on the last container
        assert_eq!(workspace.focused_container_idx(), 3);

        // Insert a container at index 4
        workspace.insert_container_at_idx(4, Container::default());

        // Should have 5 containers
        assert_eq!(workspace.containers().len(), 5);

        // Should be focused on the newly inserted container
        assert_eq!(workspace.focused_container_idx(), 4);
    }

    #[test]
    fn test_remove_container_by_idx() {
        let mut workspace = Workspace::default();

        for i in 0..3 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            workspace.add_container_to_back(container);
        }

        // Should have 3 containers
        assert_eq!(workspace.containers().len(), 3);

        // Should be focused on the last container
        assert_eq!(workspace.focused_container_idx(), 2);

        // Store the container at index 1 before removal
        let container_to_remove = workspace.containers().get(1).cloned();

        // Remove the container at index 1
        workspace.remove_container_by_idx(1);

        // Should have 2 containers
        assert_eq!(workspace.containers().len(), 2);

        // Ensure the container at index 1 before removal is no longer present
        assert!(container_to_remove.is_some());
        assert!(
            !workspace
                .containers()
                .contains(&container_to_remove.unwrap())
        );
    }

    #[test]
    fn test_remove_container() {
        let mut workspace = Workspace::default();

        for i in 0..3 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            workspace.add_container_to_back(container);
        }

        // Should have 3 containers
        assert_eq!(workspace.containers().len(), 3);

        // Should be focused on the last container
        assert_eq!(workspace.focused_container_idx(), 2);

        // Store the container at index 2 before removal
        let container_to_remove = workspace.containers().get(2).cloned();

        // Remove the container at index 2
        workspace.remove_container(2);

        // Should be focused on the previous container which is index 1
        assert_eq!(workspace.focused_container_idx(), 1);

        // Should have 2 containers
        assert_eq!(workspace.containers().len(), 2);

        // Ensure the container at index 1 before removal is no longer present
        assert!(container_to_remove.is_some());
        assert!(
            !workspace
                .containers()
                .contains(&container_to_remove.unwrap())
        );
    }

    #[test]
    fn test_focus_container() {
        let mut workspace = Workspace::default();

        for i in 0..3 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            workspace.add_container_to_back(container);
        }

        // Should have 3 containers
        assert_eq!(workspace.containers().len(), 3);

        // Should be focused on the last container
        assert_eq!(workspace.focused_container_idx(), 2);

        // Focus on container 1
        workspace.focus_container(1);
        assert_eq!(workspace.focused_container_idx(), 1);

        // Focus on container 0
        workspace.focus_container(0);
        assert_eq!(workspace.focused_container_idx(), 0);

        // Focus on container 2
        workspace.focus_container(2);
        assert_eq!(workspace.focused_container_idx(), 2);
    }

    #[test]
    fn test_focus_previous_container() {
        let mut workspace = Workspace::default();

        for i in 0..3 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            workspace.add_container_to_back(container);
        }

        // Should have 3 containers
        assert_eq!(workspace.containers().len(), 3);

        // Should be focused on the last container
        assert_eq!(workspace.focused_container_idx(), 2);

        // Focus on the previous container
        workspace.focus_previous_container();

        // Should be focused on container 1
        assert_eq!(workspace.focused_container_idx(), 1);
    }

    #[test]
    fn test_focus_last_container() {
        let mut workspace = Workspace::default();

        for i in 0..3 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            workspace.add_container_to_back(container);
        }

        // Should have 3 containers
        assert_eq!(workspace.containers().len(), 3);

        // Change focus to the first container for the test
        workspace.focus_container(0);
        assert_eq!(workspace.focused_container_idx(), 0);

        // Focus on the last container
        workspace.focus_last_container();

        // Should be focused on container 1
        assert_eq!(workspace.focused_container_idx(), 2);
    }

    #[test]
    fn test_focus_first_container() {
        let mut workspace = Workspace::default();

        for i in 0..3 {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(i));
            workspace.add_container_to_back(container);
        }

        // Should have 3 containers
        assert_eq!(workspace.containers().len(), 3);

        // Should be focused on the last container
        assert_eq!(workspace.focused_container_idx(), 2);

        // Focus on the first container
        workspace.focus_first_container();

        // Should be focused on container 1
        assert_eq!(workspace.focused_container_idx(), 0);
    }

    #[test]
    fn test_swap_containers() {
        let mut workspace = Workspace::default();

        {
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_back(container);
        }

        {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(1));
            workspace.add_container_to_back(container);
        }

        // Should have 2 containers
        assert_eq!(workspace.containers().len(), 2);

        {
            // Should be focused on container 1
            assert_eq!(workspace.focused_container_idx(), 1);

            // Should have 1 window
            let container = workspace.focused_container_mut().unwrap();
            assert_eq!(container.windows().len(), 1);
        }

        // Swap containers 0 and 1
        workspace.swap_containers(0, 1);

        {
            // Should be focused on container 0
            assert_eq!(workspace.focused_container_idx(), 1);

            let container = workspace.focused_container_mut().unwrap();
            assert_eq!(container.windows().len(), 3);
        }
    }

    #[test]
    fn test_new_container_for_window() {
        let mut workspace = Workspace::default();

        {
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(1));
            workspace.add_container_to_back(container);
        }

        // Add new window to container
        workspace.new_container_for_window(Window::from(2));

        // Container 0 should have 1 window
        let container = workspace.focused_container_mut().unwrap();
        assert_eq!(container.windows().len(), 1);

        // Should return true that window 2 exists
        assert!(workspace.contains_window(2));
    }

    #[test]
    fn test_move_window_to_container() {
        let mut workspace = Workspace::default();

        {
            // Container with 0 windows
            let container = Container::default();
            workspace.add_container_to_back(container);
        }

        {
            // Container with 3 windows
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_back(container);
        }

        // Move A Window from container 1 to container 0
        workspace.move_window_to_container(0).unwrap();

        // Focus on container 0
        workspace.focus_container(0);

        // Container 0 should have 1 window
        let container = workspace.focused_container_mut().unwrap();
        assert_eq!(container.windows().len(), 1);
    }

    #[test]
    fn test_move_window_to_non_existent_container() {
        let mut workspace = Workspace::default();

        // Add a container with one window
        let mut container = Container::default();
        container.windows_mut().push_back(Window::from(1));
        workspace.add_container_to_back(container);

        // Try to move window to a non-existent container
        let result = workspace.move_window_to_container(8);

        // Should return an error
        assert!(
            result.is_err(),
            "Expected an error when moving a window to a non-existent container"
        );
    }

    #[test]
    fn test_remove_window() {
        let mut workspace = Workspace::default();

        {
            // Container with 1 window
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_back(container);
        }

        // Remove window 1
        workspace.remove_window(1).ok();

        // Should have 2 windows
        let container = workspace.focused_container_mut().unwrap();
        assert_eq!(container.windows().len(), 2);

        // Check that window 1 is removed
        assert!(!workspace.contains_window(1));
    }

    #[test]
    fn test_new_container_for_focused_window() {
        let mut workspace = Workspace::default();

        {
            // Container with 1 window
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_back(container);
        }

        // Add focused window to new container
        workspace.new_container_for_focused_window().ok();

        // Should have 2 containers
        assert_eq!(workspace.containers().len(), 2);

        {
            // Inspect new container. Should contain 1 window. Window name should be 0
            workspace.focus_container(1);
            let container = workspace.focused_container_mut().unwrap();
            assert_eq!(container.windows().len(), 1);
            assert!(workspace.contains_window(0));
        }
    }

    #[test]
    fn test_focus_container_by_window() {
        let mut workspace = Workspace::default();

        {
            // Container with 3 windows
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_back(container);
        }

        {
            // Container with 1 window
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(4));
            workspace.add_container_to_back(container);
        }

        // Focus container by window
        workspace.focus_container_by_window(1).unwrap();

        // Should be focused on workspace 0
        assert_eq!(workspace.focused_container_idx(), 0);

        // Should be focused on window 1 and hwnd should be 1
        let focused_container = workspace.focused_container_mut().unwrap();
        assert_eq!(
            focused_container.focused_window(),
            Some(&Window { hwnd: 1 })
        );
        assert_eq!(focused_container.focused_window_idx(), 1);
    }

    #[test]
    fn test_contains_managed_window() {
        let mut workspace = Workspace::default();

        {
            // Container with 3 windows
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_back(container);
        }

        {
            // Container with 1 window
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(4));
            workspace.add_container_to_back(container);
        }

        // Should return true, window is in container 1
        assert!(workspace.contains_managed_window(4));

        // Should return true, all the windows are in container 0
        for i in 0..3 {
            assert!(workspace.contains_managed_window(i));
        }

        // Should return false since window was never added
        assert!(!workspace.contains_managed_window(5));
    }

    #[test]
    fn test_new_floating_window() {
        let mut workspace = Workspace::default();

        {
            // Container with 3 windows
            let mut container = Container::default();
            for i in 0..3 {
                container.windows_mut().push_back(Window::from(i));
            }
            workspace.add_container_to_back(container);
        }

        // Add window to floating_windows
        workspace.new_floating_window().ok();

        // Should have 1 floating window
        assert_eq!(workspace.floating_windows().len(), 1);

        // Should have only 2 windows now
        let container = workspace.focused_container_mut().unwrap();
        assert_eq!(container.windows().len(), 2);

        // Should contain hwnd 0 since this is the first window in the container
        let floating_windows = workspace.floating_windows_mut();
        assert!(floating_windows.contains(&Window { hwnd: 0 }));
    }

    #[test]
    fn hypr_float_rule_only_moves_the_named_window_and_is_idempotent() {
        let mut workspace = Workspace::default();
        let foreground = Window::from(102);
        let overlay = Window::from(101);
        for window in [overlay, foreground] {
            let mut container = Container::default();
            container.add_window(window);
            workspace.add_container_to_back(container);
        }

        assert_eq!(workspace.set_rule_floating(overlay.hwnd, true, false, |_| {}), Some(overlay));
        assert_eq!(workspace.focused_container().unwrap().focused_window(), Some(&foreground));
        assert!(workspace.contains_managed_window(foreground.hwnd));
        assert!(!workspace.contains_managed_window(overlay.hwnd));
        assert_eq!(workspace.set_rule_floating(overlay.hwnd, true, false, |_| {}), None);
        assert_eq!(workspace.floating_windows().len(), 1);
        assert_eq!(workspace.set_rule_floating(999, true, false, |_| {}), None);
    }

    #[test]
    fn hypr_tile_rule_returns_only_the_named_floater_to_the_layout() {
        let mut workspace = Workspace::default();
        let unrelated = Window::from(102);
        let target = Window::from(101);
        workspace.floating_windows_mut().extend([unrelated, target]);
        assert_eq!(workspace.set_rule_floating(target.hwnd, false, false, |_| {}), Some(target));
        assert!(workspace.contains_managed_window(target.hwnd));
        assert_eq!(workspace.floating_windows().front(), Some(&unrelated));
        assert_eq!(workspace.floating_windows().len(), 1);
        assert_eq!(workspace.set_rule_floating(target.hwnd, false, false, |_| {}), None);
    }

    #[test]
    fn append_to_same_slot_keeps_the_last_singleton_and_its_layout_state() {
        let mut ws = Workspace::default();
        for hwnd in [101, 102, 103] {
            let mut container = Container::default();
            container.add_window(Window::from(hwnd));
            ws.add_container_to_back(container);
        }
        ws.focus_container(2);
        ws.resize_dimensions = vec![None, None, Some(Rect::default())];
        let resize = ws.resize_dimensions.clone();
        assert!(ws.move_window_to_container(2).is_ok());
        assert!(ws.move_window_to_container(3).is_err());
        assert_eq!(ws.containers().len(), 3);
        assert_eq!(ws.focused_container_idx(), 2);
        for (idx, hwnd) in [101, 102, 103].into_iter().enumerate() {
            assert_eq!(ws.container_idx_for_window(hwnd), Some(idx));
        }
        assert_eq!(ws.resize_dimensions, resize);
    }

    #[test]
    fn hypr_float_hidden_stack_member_only_restores_the_target_on_a_visible_workspace() {
        let target = Window::from(101);
        let selected = Window::from(102);
        let neighbor = Window::from(103);
        for visible in [false, true] {
            for removed_selected in [false, true] {
                let mut ws = Workspace::default();
                let mut stack = Container::default();
                stack.windows_mut().extend([target, selected]);
                stack.focus_window(usize::from(!removed_selected));
                ws.add_container_to_back(stack);
                let mut tile = Container::default();
                tile.add_window(neighbor);
                ws.add_container_to_back(tile);
                let mut restored = Vec::new();
                assert_eq!(
                    ws.set_rule_floating(target.hwnd, true, visible, |w| restored.push(w)),
                    Some(target),
                );
                let expected = match (visible, removed_selected) {
                    (true, false) => vec![target],
                    (true, true) => vec![selected, target],
                    (false, _) => vec![],
                };
                assert_eq!(restored, expected);
                assert_eq!(ws.containers()[0].focused_window(), Some(&selected));
                assert_eq!(ws.focused_container().unwrap().focused_window(), Some(&neighbor));
                assert_eq!(ws.floating_windows().front(), Some(&target));
            }
        }
    }

    #[test]
    fn test_visible_windows() {
        let mut workspace = Workspace::default();

        {
            // Create and add a default Container with 2 windows
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(100));
            container.windows_mut().push_back(Window::from(200));
            workspace.add_container_to_back(container);
        }

        {
            // visible_windows should return None and 100
            let visible_windows = workspace.visible_windows();
            assert_eq!(visible_windows.len(), 2);
            assert!(visible_windows[0].is_none());
            assert_eq!(visible_windows[1].unwrap().hwnd, 100);
        }

        {
            // Create and add a default Container with 1 window
            let mut container = Container::default();
            container.windows_mut().push_back(Window::from(300));
            workspace.add_container_to_back(container);
        }

        {
            // visible_windows should return None, 100, and 300
            let visible_windows = workspace.visible_windows();
            assert_eq!(visible_windows.len(), 3);
            assert!(visible_windows[0].is_none());
            assert_eq!(visible_windows[1].unwrap().hwnd, 100);
            assert_eq!(visible_windows[2].unwrap().hwnd, 300);
        }

        // Maximize window 200
        workspace.maximized_window = Some(Window { hwnd: 200 });

        {
            // visible_windows should return 200, 100, and 300
            let visible_windows = workspace.visible_windows();
            assert_eq!(visible_windows.len(), 3);
            assert_eq!(visible_windows[0].unwrap().hwnd, 200);
            assert_eq!(visible_windows[1].unwrap().hwnd, 100);
            assert_eq!(visible_windows[2].unwrap().hwnd, 300);
        }
    }
}
