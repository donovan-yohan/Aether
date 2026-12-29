//! Hyprland on Windows: Hyprland's config, keybinds, dispatchers and IPC on top of komorebi.
//! Plan and status: HYPRLAND-PLAN.md at the repository root.

pub mod conf;
pub(crate) mod display_layout;
pub mod dispatch;
pub mod binds;
pub mod game_mode;
pub mod special;
pub mod ipc;
pub mod lua;
pub mod rules;
pub mod looks;
pub(crate) mod launch_workspace;
pub(crate) mod open_floating;
pub use launch_workspace::settle_creation_for_quit as settle_launcher_creation_for_quit;
pub mod extra;
pub mod actions;
pub mod requests;
pub mod monitors;
pub mod sunset;

use std::path::PathBuf;

/// `~/.config/hypr/hyprland.lua` (Hyprland reads it instead of hyprland.conf when it exists)
pub fn lua_path() -> PathBuf {
    config_path().with_extension("lua")
}

/// the config in use: hyprland.lua when it exists (through hyprlua.exe), else hyprland.conf
fn load_config() -> conf::HyprConf {
    // Aether: niri mode reads ~/.config/niri/config.kdl, translated into the same config
    if crate::niri::mode() {
        return crate::niri::load_as_hypr();
    }
    let lua = lua_path();
    let mut conf = if std::env::var_os("HYPRLAND_CONFIG").is_none() && !crate::niri::infinitedesk() && lua.is_file() {
        lua::load(&lua)
    } else {
        conf::HyprConf::load(&config_path())
    };
    // Ryoku (Aether's Ryoku desktop): while it runs, its Hub's Hyprland settings (gaps, borders, blur, animations -
    // settings.lua next to hyprland.conf) apply on top. Its rebinds and monitor files are left out: they target
    // Ryoku's Linux scripts and monitor names.
    let ryoku = config_path().with_file_name("settings.lua");
    if ryoku_running() && ryoku.is_file() {
        lua::merge(&ryoku, &mut conf);
    }
    conf
}

/// Ryoku's daemon is up: its control pipe (\\.\pipe\<%LOCALAPPDATA%/AetherShell/ryoku-run>/ryoku-shell.sock) exists
pub fn ryoku_running() -> bool {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return false };
    let run = PathBuf::from(local).join("AetherShell").join("ryoku-run").join("ryoku-shell.sock");
    let pipe = format!(r"\\.\pipe\{}", run.to_string_lossy().replace('\\', "/"));
    // GetFileAttributesW asks without opening the pipe (opening it would connect a client to the daemon)
    let wide: Vec<u16> = pipe.encode_utf16().chain(std::iter::once(0)).collect();
    let attrs = unsafe { windows::Win32::Storage::FileSystem::GetFileAttributesW(windows::core::PCWSTR(wide.as_ptr())) };
    attrs != windows::Win32::Storage::FileSystem::INVALID_FILE_ATTRIBUTES
}

/// `%USERPROFILE%\.config\hypr\hyprland.conf` (or `$HYPRLAND_CONFIG`, like Hyprland's `--config`)
pub fn config_path() -> PathBuf {
    if crate::niri::mode() {
        return crate::niri::config_path();
    }
    // InfiniteDesk mode: its own config next to hyprland.conf (hyprland.conf while it has none)
    if crate::niri::infinitedesk() && std::env::var_os("HYPRLAND_CONFIG").is_none() {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
        let desk = home.join(".config").join("hypr").join("infinitedesk.conf");
        if desk.is_file() {
            return desk;
        }
    }
    if let Some(path) = std::env::var_os("HYPRLAND_CONFIG") {
        return PathBuf::from(path);
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    home.join(".config").join("hypr").join("hyprland.conf")
}

use std::sync::Arc;

use parking_lot::Mutex;

use crate::core::DefaultLayout;
use crate::core::SocketMessage;
use crate::core::WindowKind;
use crate::window_manager::WindowManager;
use crate::workspace::Workspace;

/// `rgba(33ccffee)`, `rgb(33ccff)`, `0xee33ccff` -> (r, g, b); the first colour of a gradient
pub fn parse_colour(value: &str) -> Option<(u32, u32, u32)> {
    let first = value.split_whitespace().next()?.trim();
    let hex = if let Some(inner) = first.strip_prefix("rgba(").or_else(|| first.strip_prefix("rgb(")) {
        inner.trim_end_matches(')').to_string()
    } else if let Some(argb) = first.strip_prefix("0x") {
        // 0xAARRGGBB
        argb.get(2..).unwrap_or(argb).to_string()
    } else {
        return None;
    };
    let rgb = u32::from_str_radix(hex.get(0..6)?, 16).ok()?;
    Some(((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff))
}

/// Hyprland's `cursor:warp_on_change_workspace`: off by default, 1 = on unless `cursor:no_warps`, 2 = always
pub fn warps_on_workspace_change(conf: &conf::HyprConf) -> bool {
    match conf.get_i64("cursor:warp_on_change_workspace") {
        Some(2) => true,
        Some(1) => conf.get_bool("cursor:no_warps") != Some(true),
        _ => false,
    }
}

fn border_messages(conf: &conf::HyprConf) -> Vec<SocketMessage> {
    let mut out = Vec::new();
    if let Some(width) = conf.get_i64("general:border_size") {
        out.push(SocketMessage::Border(width > 0));
        out.push(SocketMessage::BorderWidth(width as i32));
    }
    if let Some((r, g, b)) = conf.get("general:col.active_border").and_then(parse_colour) {
        // every focused kind gets it (a stack, monocle or floating window would keep komorebi's blue otherwise)
        for kind in [WindowKind::Single, WindowKind::Stack, WindowKind::Monocle, WindowKind::Floating] {
            out.push(SocketMessage::BorderColour(kind, r, g, b));
        }
    }
    if let Some((r, g, b)) = conf.get("general:col.inactive_border").and_then(parse_colour) {
        out.push(SocketMessage::BorderColour(WindowKind::Unfocused, r, g, b));
    }
    out
}

static ALT_TOO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NUMBERED_WORKSPACES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn workspace_gaps(conf: &conf::HyprConf) -> (Option<i32>, Option<i32>) {
    let gaps_in = conf.get_i64("general:gaps_in").map(|v| v as i32);
    // gaps_out may be "12" or "12 12 12 12" (css order): use the first value.
    let gaps_out = conf.get("general:gaps_out").and_then(|v| v.split_whitespace().next()?.parse::<i32>().ok());
    (gaps_in, gaps_out)
}

#[derive(Clone, Copy, PartialEq)]
enum WorkspaceLayoutDefaults {
    Unchanged,
    Scrolling,
    Dwindle { set_bsp: bool, multiplier: Option<f32>, ratio: Option<f32> },
    Master { layout: DefaultLayout, mfact: f32 },
}

impl WorkspaceLayoutDefaults {
    fn from_config(conf: &conf::HyprConf) -> Self {
        match conf.get("general:layout").map(str::trim) {
            Some("master") => Self::Master {
                layout: master_layout(conf.get("master:orientation").unwrap_or("left")),
                mfact: conf.get_f64("master:mfact").unwrap_or(0.55) as f32,
            },
            Some("scrolling") => Self::Scrolling,
            layout @ (Some("dwindle" | "bsp" | "canvas" | "") | None) => Self::Dwindle {
                set_bsp: matches!(layout, Some("dwindle" | "bsp")),
                multiplier: conf.get_f64("dwindle:split_width_multiplier").map(|v| v as f32),
                // Hyprland 1.0 is even; ours is the first window's share.
                ratio: conf.get_f64("dwindle:default_split_ratio").map(|v| (v as f32 / 2.0).clamp(0.05, 0.95)),
            },
            _ => Self::Unchanged,
        }
    }

    // An option keyword applies options for the accepted layout. It isn't a
    // general:layout command and must not reselect scrolling or BSP.
    fn options_only(self) -> Self {
        match self {
            Self::Scrolling => Self::Unchanged,
            Self::Dwindle { multiplier, ratio, .. } => Self::Dwindle { set_bsp: false, multiplier, ratio },
            other => other,
        }
    }

    fn apply(self, workspace: &mut Workspace, protect_explicit: bool) {
        match self {
            Self::Dwindle { set_bsp, multiplier, ratio } => {
                if set_bsp {
                    workspace.apply_global_layout(DefaultLayout::BSP, protect_explicit);
                }
                let mut options = workspace.layout_options.unwrap_or_else(empty_layout_options);
                let mut dwindle = options.dwindle.unwrap_or_default();
                dwindle.split_width_multiplier = multiplier;
                dwindle.default_ratio = ratio;
                options.dwindle = Some(dwindle);
                workspace.layout_options = Some(options);
            }
            Self::Master { layout, mfact } => {
                workspace.apply_global_layout(layout, protect_explicit);
                workspace.layout_options = Some(with_main_ratio(workspace.layout_options, mfact));
            }
            Self::Scrolling => workspace.apply_global_layout(DefaultLayout::Scrolling, protect_explicit),
            Self::Unchanged => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct NumberedWorkspaceDefaults {
    gaps_in: Option<i32>,
    gaps_out: Option<i32>,
    layout: WorkspaceLayoutDefaults,
}

static NUMBERED_DEFAULTS: Mutex<NumberedWorkspaceDefaults> = Mutex::new(NumberedWorkspaceDefaults {
    gaps_in: None, gaps_out: None, layout: WorkspaceLayoutDefaults::Unchanged,
});

impl NumberedWorkspaceDefaults {
    fn from_config(conf: &conf::HyprConf) -> Self {
        let (gaps_in, gaps_out) = workspace_gaps(conf);
        Self { gaps_in, gaps_out, layout: WorkspaceLayoutDefaults::from_config(conf) }
    }

    fn apply(self, workspace: &mut Workspace, protect_explicit: bool) {
        workspace.container_padding = self.gaps_in.or(workspace.container_padding);
        workspace.workspace_padding = self.gaps_out.or(workspace.workspace_padding);
        self.layout.apply(workspace, protect_explicit);
    }
}

pub(crate) fn apply_numbered_workspace_defaults(workspace: &mut Workspace) {
    if !numbered_workspaces() { return; }
    NUMBERED_DEFAULTS.lock().apply(workspace, false);
}
// Preserve the last applied explicit bindings separately from generated defaults
// and resolved SUPER aliases. A refused reload must not change this view.
static CONFIGURED_BINDS: Mutex<Vec<conf::Bind>> = Mutex::new(Vec::new());

fn append_binds(extra: &[conf::Bind]) {
    let mut configured = CONFIGURED_BINDS.lock();
    if numbered_workspaces() {
        configured.extend_from_slice(extra);
        let all = if ALT_TOO.load(std::sync::atomic::Ordering::Relaxed) {
            binds::alt_variants(&configured, true)
        } else {
            configured.clone()
        };
        binds::set_binds(&all, true);
    } else {
        let mut all = binds::current_binds();
        all.extend_from_slice(extra);
        binds::set_binds(&all, false);
    }
}

pub(crate) fn numbered_workspaces() -> bool {
    NUMBERED_WORKSPACES.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn check_numbered_workspace_slot(slot: usize) -> color_eyre::Result<()> {
    if numbered_workspaces() && slot >= ipc::IDS_PER_MONITOR {
        color_eyre::eyre::bail!("workspace number must be between 1 and {} on a monitor", ipc::IDS_PER_MONITOR);
    }
    Ok(())
}

/// re-reads hyprland.conf and applies it again (hyprctl reload): binds, gaps, borders, layout - no exec-once
pub fn reload(wm: &Arc<Mutex<WindowManager>>) -> color_eyre::Result<()> {
    let pending = load(wm, load_config)?;
    ipc::broadcast_events(&["configreloaded>>".to_string()]);
    if pending {
        color_eyre::eyre::bail!("Hypr config accepted; display layout placement pending");
    }
    Ok(())
}

// Config writer lock order: config → WM → defaults/binds/rules. Allocation
// only reads the defaults, never this gate. Best-effort helpers that acquire
// WM themselves run after releasing WM, but before the next config writer.
static ACCEPTED_CONFIG: Mutex<Option<conf::HyprConf>> = Mutex::new(None);

fn check_config_admission(wm: &WindowManager) -> color_eyre::Result<()> {
    if wm.is_paused {
        color_eyre::eyre::bail!("Hypr config refused: window manager is paused");
    }
    Ok(())
}

fn apply_workspace_settings(wm: &mut WindowManager, settings: NumberedWorkspaceDefaults) {
    for monitor in wm.monitors.elements_mut() {
        let protect_explicit = monitor.display_layout_default.is_some()
            || wm.display_layout_rules.resolve(
                &wm.display_layout_inventory, monitor.id, &monitor.device_id, monitor.serial_number_id.as_deref(),
            ).is_some();
        for workspace in monitor.workspaces_mut() {
            // The workspace retains its reversible base after its rule goes away.
            settings.apply(workspace, protect_explicit || workspace.preserve_layout_base);
        }
    }
}

#[derive(Clone, Copy)]
enum DisplayPlacement { Now, GlobalRetile, TopologyRetile }

// Caller owns the WM lock. Only a changed effective layout, observed geometry,
// or unfinished placement needs a native update. None resets saved resizes.
pub(crate) fn refresh_display_layouts(wm: &mut WindowManager, retile: bool) {
    // A global config retile below will settle deferred display placements.
    refresh_display_layouts_inner(wm, &[], |_| if retile { DisplayPlacement::Now } else { DisplayPlacement::GlobalRetile });
}

pub(crate) fn refresh_display_layouts_for_geometry(
    wm: &mut WindowManager, changed_geometry: &[isize], topology_places: impl Fn(isize) -> bool,
) {
    refresh_display_layouts_inner(wm, changed_geometry, |handle| if topology_places(handle) {
        DisplayPlacement::TopologyRetile
    } else { DisplayPlacement::Now });
}

fn refresh_display_layouts_inner(
    wm: &mut WindowManager, changed_geometry: &[isize], placement_for: impl Fn(isize) -> DisplayPlacement,
) {
    wm.display_layout_rules.observe(&wm.display_layout_inventory);
    let pending = std::mem::take(&mut wm.display_layout_rules.pending_placements);
    let offset = wm.work_area_offset;
    for monitor in wm.monitors.elements_mut() {
        let handle = monitor.id;
        let installed = monitor.display_layout_default.map(|layout| (layout, monitor.display_scrolling_columns));
        let resolved = if wm.display_layout_inventory.is_empty() {
            // Withheld evidence cannot grant a new owner. Deleting or editing
            // the last selector that supported an incumbent still revokes it.
            wm.display_layout_rules.retained_default(handle, &monitor.device_id, monitor.serial_number_id.as_deref(), installed)
        } else {
            wm.display_layout_rules.resolve_options(
                &wm.display_layout_inventory, handle, &monitor.device_id, monitor.serial_number_id.as_deref(),
            )
        };
        monitor.display_scrolling_columns = resolved.and_then(|(_, columns)| columns);
        let changed_layout = (!wm.display_layout_inventory.is_empty() || installed != resolved)
            && (installed.is_some() || resolved.is_some())
            && monitor.install_display_layout_default(resolved.map(|(layout, _)| layout));
        let retry = monitor.focused_workspace_mut().and_then(|w| w.placement_identity.get())
            .is_some_and(|id| pending.contains(&(handle, id)));
        if !changed_layout && !changed_geometry.contains(&handle) && !retry { continue; }
        let placement = placement_for(handle);
        let retile = matches!(placement, DisplayPlacement::Now);
        if retile {
            monitor.update_workspace_globals(monitor.focused_workspace_idx(), monitor.work_area_offset.or(offset));
        }
        let Some(workspace) = monitor.focused_workspace_mut() else { continue; };
        if retile {
            match workspace.update_after_display_layout_change() {
                Ok(()) => continue,
                Err(error) => { tracing::warn!(%error, "hypr: display changed, but retiling failed"); }
            }
        } else if matches!(placement, DisplayPlacement::TopologyRetile) && !retry {
            continue; // The topology caller owns its own placement.
        }
        if let Some(id) = workspace.placement_identity.capture() {
            wm.display_layout_rules.pending_placements.push((handle, id));
        }
    }
}

pub(crate) fn refresh_cached_display_layout(monitor: &mut crate::monitor::Monitor, layout: Option<DefaultLayout>) {
    // Rebase the saved fallback if a cached workspace missed a global layout
    // edit. Do not touch its explicit choice, gaps, or resize state.
    let global = match NUMBERED_DEFAULTS.lock().layout {
        WorkspaceLayoutDefaults::Dwindle { set_bsp: true, .. } => Some(DefaultLayout::BSP),
        WorkspaceLayoutDefaults::Master { layout, .. } => Some(layout),
        WorkspaceLayoutDefaults::Scrolling => Some(DefaultLayout::Scrolling),
        _ => None,
    };
    if let Some(global) = global {
        for workspace in monitor.workspaces_mut() {
            if matches!(workspace.layout_source, display_layout::WorkspaceLayoutSource::DisplayDefault { .. }) {
                workspace.apply_global_layout(global, true);
            }
        }
    }
    monitor.install_display_layout_default(layout);
}

fn needs_global_retile(settings: NumberedWorkspaceDefaults) -> bool {
    !matches!(settings.layout, WorkspaceLayoutDefaults::Unchanged) || settings.gaps_in.is_some() || settings.gaps_out.is_some()
}

fn retile_configured_workspaces(wm: &mut WindowManager, settings: NumberedWorkspaceDefaults) {
    let reset_resize = matches!(settings.layout,
        WorkspaceLayoutDefaults::Master { .. } | WorkspaceLayoutDefaults::Dwindle { .. });
    if needs_global_retile(settings) {
        match wm.retile_all(!reset_resize) {
            Ok(()) => wm.display_layout_rules.pending_placements.clear(),
            Err(error) => { tracing::warn!(%error, "hypr: workspace config applied, but retiling failed"); }
        }
    }
}

// Err refuses admission (startup falls back); Ok tells reload whether native
// placement is still pending for an otherwise accepted configuration.
fn load(wm: &Arc<Mutex<WindowManager>>, read: impl FnOnce() -> conf::HyprConf) -> color_eyre::Result<bool> {
    let mut accepted = ACCEPTED_CONFIG.lock();
    let mut manager = wm.lock();
    check_config_admission(&manager)?;
    let conf = if crate::niri::mode() {
        // The legacy niri loader also publishes column settings. Keep admission
        // locked for that path; ordinary Hypr/Lua parsing has no WM side effects.
        read()
    } else {
        drop(manager);
        let conf = read();
        manager = wm.lock();
        check_config_admission(&manager)?;
        conf
    };
    let alt_too = ALT_TOO.load(std::sync::atomic::Ordering::SeqCst);
    let numbered = conf.dynamic_numbered_workspaces() && !crate::niri::mode();
    if conf.unclosed_display_layout {
        color_eyre::eyre::bail!("display layout config refused: unclosed aether:display_layout scope");
    }
    let display_rules = display_layout::Rules::parse(&conf.display_layout_entries)
        .map_err(|error| color_eyre::eyre::eyre!("aether:display_layout: {error}"))?;
    if (!manager.display_layout_rules.is_empty() || !display_rules.is_empty()) && !conf.errors.is_empty() {
        color_eyre::eyre::bail!("display layout config refused: Hypr config has parse or source errors");
    }
    let all = if alt_too { binds::alt_variants(&conf.binds, numbered) } else { conf.binds.clone() };
    let workspace_rules = rules::parse_workspace_rules(&conf);
    if numbered {
        if let Some((monitor, _)) = manager.monitors().iter().enumerate().find(|(_, monitor)| !monitor.fits_numbered_workspaces()) {
            color_eyre::eyre::bail!("numbered mode refused: monitor {} exceeds {} slots", monitor + 1, ipc::IDS_PER_MONITOR);
        }
        if !crate::monitor_reconciliator::cached_monitors_fit_numbered_workspaces() {
            color_eyre::eyre::bail!("numbered mode refused: cached display exceeds {} slots", ipc::IDS_PER_MONITOR);
        }
        if crate::WORKSPACE_MATCHING_RULES.lock().iter().any(|rule| rule.workspace_index >= ipc::IDS_PER_MONITOR) {
            color_eyre::eyre::bail!("numbered mode refused: workspace rule exceeds {} slots", ipc::IDS_PER_MONITOR);
        }
    }
    if !crate::niri::mode() {
        // Hyprland scrolling: a lone column fills the screen by default.
        crate::niri::set_config(crate::niri::NiriConfig::default());
    }
    *looks::ANIM_OVERRIDE.lock().unwrap() = None;
    let settings = NumberedWorkspaceDefaults::from_config(&conf);
    let display_rules = if crate::niri::mode() { display_layout::Rules::default() } else { display_rules };
    let display_scoped = !manager.display_layout_rules.is_empty() || !display_rules.is_empty()
        || !manager.display_layout_rules.pending_placements.is_empty();
    // Workspace rule messages only contain surviving overrides. Restore the
    // configured base first when those rules change, then replay the overrides.
    let global_update = if !display_scoped || accepted.as_ref().is_none_or(|previous|
        NumberedWorkspaceDefaults::from_config(previous) != settings) {
        Some(settings)
    } else if accepted.as_ref().is_some_and(|previous| previous.workspaces != conf.workspaces) {
        // Gap overrides changed, not the global layout. Do not reset an
        // unscoped peer's manual layout or its resize adjustments.
        Some(NumberedWorkspaceDefaults { layout: WorkspaceLayoutDefaults::Unchanged, ..settings })
    } else { None };
    manager.display_layout_rules.replace_config(display_rules);
    *NUMBERED_DEFAULTS.lock() = settings;
    if numbered && (global_update.is_some() || !numbered_workspaces()) {
        for rule in &workspace_rules {
            if let Some((m, w)) = ipc::workspace_of(rule.id)
                && let Some(monitor) = manager.monitors_mut().get_mut(m)
            {
                monitor.ensure_workspace_count(w + 1);
            }
        }
    }
    if let Some(update) = global_update {
        apply_workspace_settings(&mut manager, update);
    }
    apply_layout_globals(&conf);
    crate::window_manager::WARP_ON_WORKSPACE_CHANGE.store(warps_on_workspace_change(&conf), std::sync::atomic::Ordering::SeqCst);
    actions::configure(&conf);
    refresh_display_layouts(&mut manager, !global_update.is_some_and(needs_global_retile));
    let count = rules::set_rules(&conf.window_rules, workspace_rules);
    let (changed, unknown) = {
        let mut configured = CONFIGURED_BINDS.lock();
        let changed = NUMBERED_WORKSPACES.swap(numbered, std::sync::atomic::Ordering::Relaxed) != numbered;
        *configured = conf.binds.clone();
        (changed, binds::set_binds(&all, numbered))
    };
    if changed {
        for monitor in manager.monitors_mut() {
            for workspace in monitor.workspaces_mut() {
                workspace.numbered_overview_identity = Default::default();
            }
        }
    }
    if numbered && (changed || global_update.is_some()) {
        manager.tidy_dynamic_workspaces();
    }
    if changed || numbered {
        ipc::on_state(&crate::state::State::from(&*manager));
    }
    if let Some(update) = global_update {
        retile_configured_workspaces(&mut manager, update);
    }
    let placement_pending = !manager.display_layout_rules.pending_placements.is_empty();
    *accepted = Some(conf.clone());
    drop(manager);
    if !unknown.is_empty() {
        tracing::warn!("hypr: keys not understood: {unknown:?}");
    }
    for message in border_messages(&conf) {
        if let Err(error) = crate::process_command::run_command(wm, message) {
            tracing::warn!("hypr: applying the config: {error}");
        }
    }
    ensure_configured_desktop(&conf);
    if count > 0 {
        tracing::info!("hypr: {count} window rules");
    }
    if global_update.is_some() || changed {
        for message in rules::workspace_rule_messages() {
            let _ = crate::process_command::run_command(wm, message);
        }
    }
    looks::apply(wm, &conf);
    monitors::apply(&conf);
    tracing::info!("hypr: applied config ({} binds)", conf.binds.len());
    Ok(placement_pending)
}

fn accepted_option(key: &str) -> Option<String> {
    ACCEPTED_CONFIG.lock().as_ref()?.get(key).map(str::to_owned)
}

fn accepted_config() -> conf::HyprConf {
    ACCEPTED_CONFIG.lock().clone().unwrap_or_default()
}

fn apply_keyword(wm: &Arc<Mutex<WindowManager>>, key: &str, value: &str) -> color_eyre::Result<()> {
    let conf = conf::HyprConf::parse_str(&format!("{key} = {value}"), &config_path());
    apply_fragment(wm, &conf)
}

// Keyword and Lua updates use the same admission checks and accepted state as reload.
fn apply_fragment(wm: &Arc<Mutex<WindowManager>>, conf: &conf::HyprConf) -> color_eyre::Result<()> {
    let mut accepted = ACCEPTED_CONFIG.lock();
    let mut manager = wm.lock();
    check_config_admission(&manager)?;
    if !conf.display_layout_entries.is_empty() || conf.unclosed_display_layout {
        color_eyre::eyre::bail!("edit aether:display_layout in hyprland.conf and reload");
    }
    if conf.options.contains_key("general:dynamic_numbered_workspaces") {
        color_eyre::eyre::bail!("edit general:dynamic_numbered_workspaces in hyprland.conf and reload");
    }
    if !conf.errors.is_empty() {
        color_eyre::eyre::bail!("{}", conf.errors.join("\n"));
    }
    if !conf.window_rules.is_empty() {
        rules::add_rules(&conf.window_rules);
    }
    if !conf.binds.is_empty() {
        append_binds(&conf.binds);
    }
    let full = accepted.get_or_insert_with(conf::HyprConf::default);
    full.options.extend(conf.options.clone());
    full.beziers.extend(conf.beziers.iter().cloned());
    full.animations.extend(conf.animations.iter().cloned());
    let layout_keyword = conf.options.keys().any(|k| k == "general:layout" || k.starts_with("master:") || k.starts_with("dwindle:"));
    let (gaps_in, gaps_out) = workspace_gaps(conf);
    if layout_keyword || gaps_in.is_some() || gaps_out.is_some() {
        let effective = NumberedWorkspaceDefaults::from_config(full);
        *NUMBERED_DEFAULTS.lock() = effective;
        let layout = if conf.options.contains_key("general:layout") {
            effective.layout
        } else if layout_keyword {
            effective.layout.options_only()
        } else {
            WorkspaceLayoutDefaults::Unchanged
        };
        let settings = NumberedWorkspaceDefaults { gaps_in, gaps_out, layout };
        apply_workspace_settings(&mut manager, settings);
        if layout_keyword {
            apply_layout_globals(full);
        }
        retile_configured_workspaces(&mut manager, settings);
    }
    if conf.options.contains_key("animations:enabled") {
        *looks::ANIM_OVERRIDE.lock().unwrap() = conf.get_bool("animations:enabled");
    }
    if conf.options.keys().any(|k| k.starts_with("cursor:")) {
        crate::window_manager::WARP_ON_WORKSPACE_CHANGE.store(warps_on_workspace_change(full), std::sync::atomic::Ordering::SeqCst);
    }
    drop(manager);

    for message in border_messages(conf) {
        if let Err(error) = crate::process_command::run_command(wm, message) {
            tracing::warn!("hypr: applying border settings: {error}");
        }
    }
    if layout_keyword {
        ensure_configured_desktop(full);
    }
    if !conf.beziers.is_empty() || !conf.animations.is_empty() || conf.options.keys().any(|key| {
        key.starts_with("animation") || key.starts_with("bezier") || key.starts_with("decoration:")
            || key.starts_with("general:col") || key.starts_with("aether:")
    }) {
        looks::apply(wm, full);
    }
    Ok(())
}

/// `komorebi --hyprland`: reads hyprland.conf, applies it, starts the keybinds, runs `exec-once`.
/// `alt_too` (`--hyprland-alt`): every SUPER bind also works with ALT.
pub fn start(wm: Arc<Mutex<WindowManager>>, alt_too: bool) {
	let _ = start_with_startup_commands(wm, alt_too, false);
}

#[doc(hidden)]
pub fn start_with_startup_commands(wm: Arc<Mutex<WindowManager>>, alt_too: bool, deferred: bool) -> Vec<String> {
    let path = if lua_path().is_file() && std::env::var_os("HYPRLAND_CONFIG").is_none() { lua_path() } else { config_path() };
    let conf = load_config();
    for error in &conf.errors {
        tracing::warn!("hyprland.conf: {error}");
    }
    tracing::info!("hypr: {} binds, {} options from {}", conf.binds.len(), conf.options.len(), path.display());

    ALT_TOO.store(alt_too, std::sync::atomic::Ordering::SeqCst);
    // There is no event consumer until configuration and rules are ready.
    // Stage one entry per startup HWND at its position among native events.
    {
        let mut manager = wm.lock();
        let receiver = manager.incoming_events.clone();
        special::canvas_adopt_marked(|event| manager.follow_ups.enqueue(&receiver, event));
    }
    if alt_too {
        let extra = binds::with_alt_variants(&conf.binds).len() - conf.binds.len();
        tracing::info!("hypr: ALT works like SUPER ({extra} binds with both)");
    }
    if let Err(error) = load(&wm, || conf.clone()) {
        // Startup has no previously applied Hypr config. Keep the legacy
        // routes and still install the user's explicit legacy configuration.
        tracing::warn!(%error, "hypr: keeping legacy workspace mode at startup");
        let mut legacy = conf.clone();
        legacy.options.remove("general:dynamic_numbered_workspaces");
        legacy.display_layout_entries.clear();
        legacy.unclosed_display_layout = false;
        if let Err(error) = load(&wm, || legacy) {
            tracing::warn!(%error, "hypr: failed to load startup configuration");
        }
    }


    let mut commands = conf.exec_once.into_iter().chain(conf.exec).collect::<Vec<_>>();
    if !deferred {
        for command in commands.drain(..) {
            binds::exec(&command);
        }
    }

    ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
    rules::start(wm.clone());
    adopt_open_windows(&wm);
    ipc::start_with_reader(wm.clone(), crate::process_event::listen_for_events);
    actions::start(wm.clone());
    game_mode::start();
    binds::start(wm);
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warp_on_change_workspace_is_off_unless_the_config_asks() {
        let warps = |text: &str| warps_on_workspace_change(&conf::HyprConf::parse_str(text, std::path::Path::new(".")));
        assert!(!warps(""));
        assert!(!warps("cursor {\n warp_on_change_workspace = 0\n}\n"));
        assert!(warps("cursor {\n warp_on_change_workspace = 1\n}\n"));
        assert!(!warps("cursor {\n warp_on_change_workspace = 1\n no_warps = true\n}\n"));
        assert!(warps("cursor {\n warp_on_change_workspace = 2\n no_warps = true\n}\n"));
    }

    #[test]
    fn colours() {
        assert_eq!(parse_colour("rgba(33ccffee) rgba(00ff99ee) 45deg"), Some((0x33, 0xcc, 0xff)));
        assert_eq!(parse_colour("rgb(595959)"), Some((0x59, 0x59, 0x59)));
        assert_eq!(parse_colour("0xee33ccff"), Some((0x33, 0xcc, 0xff)));
        assert_eq!(parse_colour("nonsense"), None);
    }

    #[test]
    fn games_are_never_tiled() {
        assert!(is_game("TankWindowClass", "C:/Program Files (x86)/Overwatch/_retail_/Overwatch.exe"));
        assert!(is_game("Whatever", r"D:\SteamLibrary\steamapps\common\Game\game.exe"));
        assert!(is_game("UnrealWindow", "C:/x.exe"));
        assert!(!is_game("Chrome_WidgetWin_1", "C:/Program Files/Discord/Discord.exe"));
        assert!(!is_game("Qt5QWindowIcon", r"C:\Program Files (x86)\Battle.net\Battle.net.exe"));
        // an SDL game is one, Steam's own window (the same class) is not; nor are launchers in a game folder
        assert!(is_game("SDL_app", r"D:\Games\thing\thing.exe"));
        assert!(!is_game("SDL_app", r"C:\Program Files (x86)\Steam\bin\cef\cef.win64\steamwebhelper.exe"));
        assert!(!is_game("UnrealWindow", r"C:\Program Files\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"));
        assert!(!is_game("Any", r"D:\SteamLibrary\steamapps\common\wallpaper_engine\bin\ui32.exe"));
    }

    #[test]
    fn border_config_messages() {
        let c = conf::HyprConf::parse_str("general {\n gaps_in = 5\n gaps_out = 12\n border_size = 2\n layout = dwindle\n col.active_border = rgba(33ccffee) rgba(00ff99ee) 45deg\n}\n", std::path::Path::new("."));
        let messages = border_messages(&c);
        let text = serde_json::to_string(&messages).unwrap();
        assert!(text.contains("BorderWidth"));
        assert_eq!(messages.len(), 2 + 4); // enable, width, four focused border colours
    }
}

// ------------------------------------------------------------------ every window is tiled (like Hyprland)

/// set by `start`: komorebi runs as the Hyprland window manager
pub static ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn managed_anywhere(wm: &WindowManager, hwnd: isize) -> bool {
    wm.monitors().iter().any(|m| m.workspaces().iter().any(|w| w.contains_window(hwnd)))
}

/// A window komorebi does not hold anywhere (it was already open when komorebi started, or came back from somewhere
/// komorebi lost track of it) is handed to komorebi, like Hyprland manages every window. Returns true when it
/// queued that (the Manage event does the rest).
pub(crate) fn adopt_unmanaged(wm: &mut WindowManager, window: crate::Window) -> bool {
    if !ACTIVE.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    if managed_anywhere(wm, window.hwnd) || special::is_special(window.hwnd) || actions::is_parked(window.hwnd) || crate::windows_api::WindowsApi::is_iconic(window.hwnd) {
        return false;
    }
    let mut debug = crate::window::RuleDebug::default();
    if !matches!(window.should_manage(None, &mut debug), Ok(true)) {
        return false;
    }
    tracing::info!("hypr: managing {} ({}) - it was not tiled", window.hwnd, window.exe().unwrap_or_default());
    wm.follow_ups.enqueue(&wm.incoming_events, crate::window_manager_event::WindowManagerEvent::Manage(window));
    true
}

static RECHECKING: std::sync::LazyLock<Mutex<std::collections::HashSet<isize>>> =
    std::sync::LazyLock::new(|| Mutex::new(std::collections::HashSet::new()));

/// A window that was turned down when it appeared (no title yet, still cloaked, still sizing up - Zen, Electron
/// and UWP apps do that) was never looked at again: it stayed floating until Task View / Alt+Tab focused it.
/// Look again for a few seconds and tile it as soon as it qualifies (2026-12-07).
pub fn recheck_later(window: crate::Window, rules: &crate::window::RuleDebug) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GetWindowLongPtrW, GWL_EXSTYLE, GWL_STYLE, GW_OWNER};
    if !ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
        || rules.matches_permaignore_class.is_some()
        || (rules.matches_ignore_identifier.is_some() && rules.matches_managed_override.is_none())
    {
        return;
    }
    // only real app windows: top level, no owner (dialogs, menus, tooltips have one), not a tool window
    let h = HWND(window.hwnd as _);
    let owned = unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    if owned || style & 0x4000_0000 != 0 /* WS_CHILD */ || ex & 0x80 != 0 /* WS_EX_TOOLWINDOW */ || ex & 0x0800_0000 != 0
    /* WS_EX_NOACTIVATE */
    {
        return;
    }
    if !RECHECKING.lock().insert(window.hwnd) {
        return;
    }
    tracing::info!(
        "hypr: {} ({}) not tiled yet (title {}, size {}x{}, cloaked {}) - looking again",
        window.hwnd,
        window.exe().unwrap_or_default(),
        rules.has_title,
        rules.has_minimum_width,
        rules.has_minimum_height,
        rules.is_cloaked
    );
    std::thread::spawn(move || {
        use crate::windows_api::WindowsApi;
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            if !WindowsApi::is_window(window.hwnd) {
                break;
            }
            if !WindowsApi::is_window_visible(window.hwnd) || WindowsApi::is_iconic(window.hwnd) {
                continue;
            }
            let mut debug = crate::window::RuleDebug::default();
            if matches!(window.should_manage(None, &mut debug), Ok(true)) {
                tracing::info!("hypr: {} ({}) qualifies now - tiling it", window.hwnd, window.exe().unwrap_or_default());
                // the Manage handler skips windows that are already held somewhere
                let _ = crate::winevent_listener::event_tx().send(crate::window_manager_event::WindowManagerEvent::Manage(window));
                break;
            }
        }
        RECHECKING.lock().remove(&window.hwnd);
    });
}

/// at start: every open window that komorebi left out
fn adopt_open_windows(wm: &Arc<Mutex<WindowManager>>) {
    let Ok(windows) = crate::windows_api::WindowsApi::alt_tab_windows() else { return };
    let mut wm = wm.lock();
    let adopted = windows.into_iter().filter(|w| adopt_unmanaged(&mut wm, *w)).count();
    if adopted > 0 {
        tracing::info!("hypr: {adopted} open windows were not tiled - tiling them now");
    }
}

// ------------------------------------------------------------------ dwindle (Hyprland's layout on komorebi's BSP)

fn empty_layout_options() -> crate::core::LayoutOptions {
    crate::core::LayoutOptions { scrolling: None, grid: None, column_ratios: None, row_ratios: None, dwindle: None }
}

fn apply_layout_globals(conf: &conf::HyprConf) {
    let split = conf.get_f64("dwindle:force_split").unwrap_or(0.0).clamp(0.0, 2.0) as u8;
    crate::animation::FORCE_SPLIT.store(split, std::sync::atomic::Ordering::Relaxed);
    let live = conf.get_bool("aether:toggle_live_resize").unwrap_or(false);
    crate::animation::TOGGLE_LIVE_RESIZE.store(live, std::sync::atomic::Ordering::Relaxed);
}

fn ensure_configured_desktop(conf: &conf::HyprConf) {
    if conf.get_bool("aether:desktop_window").unwrap_or(true) { crate::progman::ensure(); }
}

/// `togglesplit` / `resizeactive` on a dwindle workspace, done on the split itself. False when the focused workspace
/// is not dwindle (the generic dispatchers then run).
pub fn dwindle_action(wm: &Arc<Mutex<WindowManager>>, dispatcher: &str, arg: &str) -> bool {
    let mut wm = wm.lock();
    let Ok(workspace) = wm.focused_workspace_mut() else { return false };
    if !matches!(workspace.layout, crate::core::Layout::Default(DefaultLayout::BSP)) {
        return false;
    }
    let Some(mut options) = workspace.layout_options.and_then(|o| o.dwindle) else { return false };
    let len = workspace.containers().len();
    let focused = workspace.focused_container_idx();
    if len < 2 {
        return true;
    }
    // a workspace with a split tree (a window was placed by the mouse): change the tree
    {
        let mut parts = arg.split_whitespace();
        let dx: f32 = parts.next().and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(0.0);
        let dy: f32 = parts.next().and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(0.0);
        let ids: Vec<String> = workspace.containers().iter().map(|c| c.id.clone()).collect();
        let tiles = &workspace.latest_layout;
        let left = tiles.iter().map(|r| r.left).min().unwrap_or(0);
        let top = tiles.iter().map(|r| r.top).min().unwrap_or(0);
        let right = tiles.iter().map(|r| r.left + r.right).max().unwrap_or(0);
        let bottom = tiles.iter().map(|r| r.top + r.bottom).max().unwrap_or(0);
        let area = crate::core::Rect { left, top, right: right - left, bottom: bottom - top };
        if matches!(dispatcher, "togglesplit" | "resizeactive")
            && crate::dwindle_tree::action(&ids, &ids[focused], &area, crate::dwindle_tree::Params::from(&options), dispatcher, dx, dy)
        {
            let follow = wm.mouse_follows_focus;
            let _ = wm.update_focused_workspace(follow, false);
            return true;
        }
    }
    match dispatcher {
        "togglesplit" => {
            // the split that made the focused window's place (the last window shares the one before)
            let split = dwindle_chain_split(len, focused);
            if split < 32 {
                options.flips ^= 1 << split;
            }
        }
        "resizeactive" => {
            let mut parts = arg.split_whitespace();
            let dx: f32 = parts.next().and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(0.0);
            let dy: f32 = parts.next().and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(0.0);
            // the space the layout fills: the bounding box of the current tiles
            let tiles = &workspace.latest_layout;
            if tiles.len() != len {
                return false;
            }
            let left = tiles.iter().map(|r| r.left).min().unwrap_or(0);
            let top = tiles.iter().map(|r| r.top).min().unwrap_or(0);
            let right = tiles.iter().map(|r| r.left + r.right).max().unwrap_or(0);
            let bottom = tiles.iter().map(|r| r.top + r.bottom).max().unwrap_or(0);
            let area = crate::core::Rect { left, top, right: right - left, bottom: bottom - top };
            let (_, splits) = komorebi_layouts::dwindle(&area, len, &options);
            for (delta, side_by_side) in [(dx, true), (dy, false)] {
                if delta == 0.0 {
                    continue;
                }
                // the focused window grows: its own split (it is the first part) or the nearest split above it (it is
                // in the rest) that runs this way
                let pick = if focused < splits.len() && splits[focused].side_by_side == side_by_side {
                    Some((focused, 1.0))
                } else {
                    (0..focused.min(splits.len())).rev().find(|j| splits[*j].side_by_side == side_by_side).map(|j| (j, -1.0))
                };
                let Some((split, sign)) = pick else { continue };
                if split >= komorebi_layouts::DWINDLE_MAX_SPLITS {
                    continue;
                }
                let size = if side_by_side { splits[split].area.right } else { splits[split].area.bottom } as f32;
                if size <= 0.0 {
                    continue;
                }
                let current = Some(options.ratios[split]).filter(|r| *r > 0.0).unwrap_or(options.default_ratio.unwrap_or(0.5));
                options.ratios[split] = (current + sign * delta / size).clamp(0.05, 0.95);
            }
        }
        _ => return false,
    }
    let mut layout_options = workspace.layout_options.unwrap_or_else(empty_layout_options);
    layout_options.dwindle = Some(options);
    workspace.layout_options = Some(layout_options);
    let follow = wm.mouse_follows_focus;
    let _ = wm.update_focused_workspace(follow, false);
    true
}

fn dwindle_chain_split(len: usize, focused: usize) -> usize {
    if focused + 1 >= len { len - 2 } else { focused }
}

/// Model-only variant for the overview. No whole-workspace mirror fallback.
pub(crate) fn toggle_overview_split(workspace: &mut crate::workspace::Workspace) -> bool {
    use crate::core::Layout;
    use komorebi_layouts::DWINDLE_MAX_SPLITS;
    if !matches!(workspace.layout, Layout::Default(DefaultLayout::BSP))
        || workspace.containers().len() < 2
        || workspace.has_active_layout_options_rule()
    {
        return false;
    }
    let Some(mut layout_options) = workspace.effective_layout_options() else {
        return false;
    };
    let Some(mut dwindle) = layout_options.dwindle else {
        return false;
    };
    let ids: Vec<String> = workspace
        .containers()
        .iter()
        .map(|c| c.id.clone())
        .collect();
    let focused = workspace.focused_container_idx();
    let Some(id) = ids.get(focused) else {
        return false;
    };
    match crate::dwindle_tree::toggle_exact(
        &ids,
        id,
        workspace.layout_area(),
        crate::dwindle_tree::Params::from(&dwindle),
    ) {
        Some(true) => true,
        Some(false) => {
            let split = dwindle_chain_split(ids.len(), focused);
            if split >= DWINDLE_MAX_SPLITS {
                return false;
            }
            dwindle.flips ^= 1 << split;
            layout_options.dwindle = Some(dwindle);
            workspace.layout_options = Some(layout_options);
            true
        }
        None => false,
    }
}

// ------------------------------------------------------------------ master layout

fn master_layout(orientation: &str) -> DefaultLayout {
    match orientation.trim() {
        "right" => DefaultLayout::RightMainVerticalStack,
        "top" | "bottom" => DefaultLayout::HorizontalStack,
        "center" => DefaultLayout::UltrawideVerticalStack,
        _ => DefaultLayout::VerticalStack,
    }
}

fn with_main_ratio(options: Option<crate::core::LayoutOptions>, mfact: f32) -> crate::core::LayoutOptions {
    let mut options = options.unwrap_or_else(empty_layout_options);
    let mut ratios = options.column_ratios.unwrap_or([None; komorebi_layouts::MAX_RATIOS]);
    ratios[0] = Some(mfact.clamp(0.1, 0.9));
    options.column_ratios = Some(ratios);
    options
}

pub(crate) fn master_variant(layout: &crate::core::Layout) -> Option<DefaultLayout> {
    match layout {
        crate::core::Layout::Default(
            l @ (DefaultLayout::VerticalStack
            | DefaultLayout::RightMainVerticalStack
            | DefaultLayout::HorizontalStack
            | DefaultLayout::UltrawideVerticalStack),
        ) => Some(*l),
        _ => None,
    }
}

pub(crate) fn master_orientation(current: DefaultLayout, side: &str) -> DefaultLayout {
    match side {
        "next" => match current {
            DefaultLayout::VerticalStack => DefaultLayout::HorizontalStack,
            DefaultLayout::HorizontalStack => DefaultLayout::RightMainVerticalStack,
            DefaultLayout::RightMainVerticalStack => DefaultLayout::UltrawideVerticalStack,
            _ => DefaultLayout::VerticalStack,
        },
        "prev" => match current {
            DefaultLayout::VerticalStack => DefaultLayout::UltrawideVerticalStack,
            DefaultLayout::UltrawideVerticalStack => DefaultLayout::RightMainVerticalStack,
            DefaultLayout::RightMainVerticalStack => DefaultLayout::HorizontalStack,
            _ => DefaultLayout::VerticalStack,
        },
        side => master_layout(side),
    }
}

/// `layoutmsg` on a master workspace: mfact exact N / mfact +-N, orientationleft/right/top/bottom/center/next/prev
pub fn master_action(wm: &Arc<Mutex<WindowManager>>, arg: &str) -> bool {
    let mut words = arg.split_whitespace();
    let command = words.next().unwrap_or("");
    let mut wm = wm.lock();
    let Ok(workspace) = wm.focused_workspace_mut() else {
        return false;
    };
    let Some(current) = master_variant(&workspace.layout) else {
        return false;
    };
    match command {
        "mfact" => {
            let (exact, value) = match (words.next(), words.next()) {
                (Some("exact"), Some(v)) => (true, v),
                (Some(v), _) => (false, v),
                _ => return true,
            };
            let Ok(value) = value.parse::<f32>() else { return true };
            let now = workspace.layout_options.and_then(|o| o.column_ratios).and_then(|r| r[0]).unwrap_or(0.5);
            let mfact = if exact { value } else { now + value };
            workspace.layout_options = Some(with_main_ratio(workspace.layout_options, mfact));
        }
        c if c.starts_with("orientation") => {
            let next = master_orientation(current, &c["orientation".len()..]);
            workspace.set_explicit_layout(crate::core::Layout::Default(next));
        }
        _ => return false,
    }
    let follow = wm.mouse_follows_focus;
    let _ = wm.update_focused_workspace(follow, false);
    true
}

// ------------------------------------------------------------------ fullscreen 0: the whole monitor

static FULLSCREEN: std::sync::LazyLock<Mutex<std::collections::HashMap<isize, (crate::core::Rect, u32)>>> =
    std::sync::LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

/// the entry for a window in true fullscreen, if it is still the same window: a closed window leaves its hwnd behind, and
/// Windows hands that value to a later window, whose first `fullscreen 0` would then be swallowed as "leaving". Both the
/// liveness check and the process id are needed: a dead hwnd is dropped, a recycled one belongs to another process.
fn fullscreen_entry(hwnd: isize) -> Option<(crate::core::Rect, u32)> {
    let mut entries = FULLSCREEN.lock();
    let entry = entries.get(&hwnd).copied()?;
    let alive = crate::windows_api::WindowsApi::is_window(hwnd);
    if !alive || crate::windows_api::WindowsApi::window_thread_process_id(hwnd).0 != entry.1 {
        entries.remove(&hwnd);
        return None;
    }
    Some(entry)
}

/// the rect of a window in true fullscreen (workspace.rs places the monocle window there, not in the work area)
pub fn fullscreen_rect(hwnd: isize) -> Option<crate::core::Rect> {
    fullscreen_entry(hwnd).map(|(rect, _)| rect)
}

/// `fullscreen 0`: the focused window covers its whole monitor - Aether hides its bars for an app that covers the
/// monitor. Again: back to tiling.
pub fn toggle_true_fullscreen(wm: &Arc<Mutex<WindowManager>>) {
    let Ok(hwnd) = crate::windows_api::WindowsApi::foreground_window() else { return };
    let (size, in_monocle) = {
        let wm = wm.lock();
        let Some(monitor) = wm.focused_monitor() else { return };
        let in_monocle = wm.focused_workspace().map(|w| w.monocle_container.is_some()).unwrap_or(false);
        (monitor.size, in_monocle)
    };
    if let Some(message) = fullscreen_message(hwnd, size, in_monocle) {
        let _ = crate::process_command::run_command(wm, message);
    }
}

fn fullscreen_message(hwnd: isize, size: crate::core::Rect, in_monocle: bool) -> Option<crate::core::SocketMessage> {
    use crate::core::SocketMessage;
    let pid = crate::windows_api::WindowsApi::window_thread_process_id(hwnd).0;
    if pid == 0 {
        return None;
    }
    let mut entries = FULLSCREEN.lock();
    if entries.remove(&hwnd).is_some_and(|(_, previous)| previous == pid) {
        return in_monocle.then_some(SocketMessage::ToggleMonocle);
    }
    entries.insert(hwnd, (size, pid));
    Some(if in_monocle { SocketMessage::Retile } else { SocketMessage::ToggleMonocle })
}

/// Aether: windows the WM never tiles. A game in borderless fullscreen (no caption, covering its whole monitor) is
/// left exactly where it is, so tiling never moves, resizes or redraws around it; no-activate windows are popups
/// (notification toasts); Steam's "who is online / new message / now playing" toasts are steamwebhelper windows
/// titled notificationtoasts_*.
/// Aether: a splash screen (an app's "starting / loading / updating" window) is never tiled - it stays where the
/// app put it until it closes. Checked before every manage rule, so not even a forced "manage" can tile one.
/// A splash is:
///   - named so: title or class containing splash / updater / "loading" / "starting", or a known splash class; or
///   - built like one: no title-bar frame, not resizable, no maximise button, and smaller than ~3/4 of its monitor
///     (real apps without a title bar - Discord, Spotify, VS Code - still keep their maximise button)
pub fn is_splash(hwnd: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::GetMonitorInfoW;
    use windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST;
    use windows::Win32::Graphics::Gdi::MONITORINFO;
    use windows::Win32::Graphics::Gdi::MonitorFromWindow;
    use windows::Win32::UI::WindowsAndMessaging::GWL_STYLE;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    const WS_CAPTION: isize = 0x00C0_0000;
    const WS_THICKFRAME: isize = 0x0004_0000;
    const WS_MAXIMIZEBOX: isize = 0x0001_0000;

    let title = crate::windows_api::WindowsApi::window_text_w(hwnd).unwrap_or_default().to_lowercase();
    let class = crate::windows_api::WindowsApi::real_window_class_w(hwnd).unwrap_or_default().to_lowercase();

    // named like a splash
    const CLASSES: [&str; 6] = ["splash", "bootstrapupdateuiclass", "msosplash", "vssplashscreen", "sunawtwindow", "jetbrains-splash"];
    if CLASSES.iter().any(|c| class.contains(c)) {
        return true;
    }
    const TITLES: [&str; 6] = ["splash", "updater", "updating", "loading...", "starting...", "is starting"];
    if TITLES.iter().any(|t| title.contains(t)) {
        return true;
    }

    // built like a splash
    unsafe {
        let h = HWND(hwnd as _);
        let style = GetWindowLongPtrW(h, GWL_STYLE) as isize;
        if style & WS_CAPTION == WS_CAPTION || style & WS_THICKFRAME != 0 || style & WS_MAXIMIZEBOX != 0 {
            return false;
        }
        let mut rect = Default::default();
        if GetWindowRect(h, &mut rect).is_err() {
            return false;
        }
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return false;
        }
        let m = info.rcWork;
        let (w, hgt) = ((rect.right - rect.left) as i64, (rect.bottom - rect.top) as i64);
        let (mw, mh) = ((m.right - m.left) as i64, (m.bottom - m.top) as i64);
        w > 0 && hgt > 0 && w * 4 < mw * 3 && hgt * 4 < mh * 3
    }
}

/// A game window (engine window class, or an exe in a game library folder): AetherWM never tiles these.
pub fn is_game(class: &str, path: &str) -> bool {
    let p = path.to_ascii_lowercase().replace('/', "\\");
    let exe = p.rsplit('\\').next().unwrap_or("");
    // Launchers and apps that look like a game but are not one: Steam's own window is an SDL_app, Epic's and
    // Riot's launchers sit in the same folder as their games. Taken for a game, an open Steam window kept game
    // mode on for good: no animations, no gaps (2026-12-14).
    const NOT_GAMES: [&str; 8] = [
        "steam.exe",
        "steamwebhelper.exe",
        "epicgameslauncher.exe",
        "epicwebhelper.exe",
        "riotclientservices.exe",
        "riotclientux.exe",
        "riotclientuxrender.exe",
        "riot client.exe",
    ];
    if NOT_GAMES.contains(&exe) || p.contains("\\steamapps\\common\\wallpaper_engine\\") {
        return false;
    }
    const CLASSES: [&str; 8] = [
        "TankWindowClass",   // Blizzard (Overwatch, Diablo, WoW)
        "UnrealWindow",      // Unreal Engine (Fortnite, Valorant, ...)
        "UnityWndClass",     // Unity
        "Valve001",          // Source / Source 2 (CS2, Dota 2)
        "SDL_app",           // SDL games (many Steam ports)
        "CryENGINE",
        "RiotWindowClass",   // League of Legends in-game
        "LaunchUnrealUWindowsClient",
    ];
    if CLASSES.contains(&class) {
        return true;
    }
    const FOLDERS: [&str; 7] = [
        "\\steamapps\\common\\",
        "\\epic games\\",
        "\\riot games\\",
        "\\xboxgames\\",
        "\\_retail_\\",       // Blizzard games (Overwatch\_retail_\Overwatch.exe)
        "\\gog galaxy\\games\\",
        "\\ea games\\",
    ];
    if FOLDERS.iter().any(|f| p.contains(f)) {
        return true;
    }
    const EXES: [&str; 2] = ["robloxplayerbeta.exe", "minecraft.exe"];
    EXES.contains(&exe)
}

pub fn leave_alone(hwnd: isize) -> bool {
    // The adjacent CLI's chooser and prompts are controls, not app windows.
    if open_floating::is_chooser_window(hwnd) {
        return true;
    }
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::GetMonitorInfoW;
    use windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST;
    use windows::Win32::Graphics::Gdi::MONITORINFO;
    use windows::Win32::Graphics::Gdi::MonitorFromWindow;
    use windows::Win32::UI::WindowsAndMessaging::GWL_STYLE;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    const WS_CAPTION: isize = 0x00C0_0000;
    let ex = crate::windows_api::WindowsApi::gwl_ex_style(hwnd).unwrap_or(0) as isize;
    if ex & WS_EX_NOACTIVATE != 0 {
        return true;
    }
    let title = crate::windows_api::WindowsApi::window_text_w(hwnd).unwrap_or_default();
    if title.starts_with("notificationtoasts") {
        return true;
    }
    unsafe {
        let h = HWND(hwnd as _);
        let style = GetWindowLongPtrW(h, GWL_STYLE) as isize;
        if style & WS_CAPTION == WS_CAPTION {
            return false;
        }
        let mut rect = Default::default();
        if GetWindowRect(h, &mut rect).is_err() {
            return false;
        }
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return false;
        }
        let m = info.rcMonitor;
        rect.left <= m.left && rect.top <= m.top && rect.right >= m.right && rect.bottom >= m.bottom
    }
}
