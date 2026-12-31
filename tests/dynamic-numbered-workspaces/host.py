#!/usr/bin/env python3
"""Execute the shipping key resolution, matching and numeric dispatcher on a non-Windows host."""
from pathlib import Path
import os
import re
import subprocess
import sys
import tempfile

root = Path(os.environ.get('AETHER_PROBE_SOURCE', Path(__file__).resolve().parents[2]))
src = root / 'aetherwm/komorebi/src'

def cut(file, left, right):
    text = (src / file).read_text()
    start = text.index(left)
    return text[start:text.index(right, start + len(left))]

binds = 'hypr/binds.rs'
conf = 'hypr/conf.rs'
dispatch = 'hypr/dispatch.rs'
monitor = 'monitor.rs'
overview = 'overview.rs'
ipc = 'hypr/ipc.rs'
display_module = src / 'hypr/display_layout.rs'
has_display_layouts = display_module.is_file()
has_restore_transitions = has_display_layouts and 'fn restore_focus_candidate(' in (src / 'workspace.rs').read_text()
has_appearance = 'impl AppearanceSlot {' in (src / ipc).read_text()
if not has_display_layouts:
    if sys.argv[1:2] == ['--ownership']:
        raise SystemExit('display ownership tests require a source with hypr/display_layout.rs')
    print('Pre-display-layout source: running common numbered-workspace cases only.', flush=True)
source = '\n'.join([
    'use std::path::{Path, PathBuf}; use std::collections::BTreeMap;',
    '''mod lua {
        pub fn merge(_: &std::path::Path, _: &mut super::HyprConf) { unreachable!() }
        pub fn translate_call(_: &str) -> (String, String) { unreachable!() }
    }''',
    'mod glob { pub fn glob(_: &str) -> Result<Vec<Result<std::path::PathBuf, ()>>, ()> { unreachable!() } }',
    'mod tracing { macro_rules! log { ($($t:tt)*) => {} } pub(crate) use log as warn; pub(crate) use log as info; pub(crate) use log as debug; pub(crate) use log as error; }',
    'use hypr::ipc;',
    ('mod display_layout { ' + display_module.read_text() + ' }\nuse display_layout::PREFIX as DISPLAY_LAYOUT_PREFIX;'
     if has_display_layouts else ''),
    cut(conf, '#[derive(Debug, Clone, Default, PartialEq)]', '#[cfg(test)]'),
    cut(binds, 'const SHIFT:', 'enum Job'),
    cut(binds, 'fn mod_bits(', '\n}') + '\n}',
    cut(binds, 'fn modifier_bit(' if 'fn modifier_bit(' in (src / binds).read_text() else 'pub fn vk_for(', '/// Replaces the bind table'),
    'const MAPVK_VSC_TO_VK: u32 = 1; #[allow(non_snake_case)] unsafe fn MapVirtualKeyW(scan: u32, _: u32) -> u32 { match scan { 2..=10 => scan + 47, 11 => 48, _ => 0 } }',
    'const IDS_PER_MONITOR: usize = 10;',
    'mod color_eyre { pub type Result<T> = std::result::Result<T, String>; }',
    'macro_rules! bail { ($($t:tt)*) => { return Err(format!($($t)*)) }; }',
    'use std::sync::RwLock; struct Lock<T>(RwLock<T>); impl<T> Lock<T> { fn write(&self) -> std::sync::RwLockWriteGuard<\'_, T> { self.0.write().unwrap() } fn read(&self) -> std::sync::RwLockReadGuard<\'_, T> { self.0.read().unwrap() } } static TABLE: Lock<Vec<Compiled>> = Lock(RwLock::new(Vec::new())); static SUBMAP: Lock<Option<String>> = Lock(RwLock::new(None));',
    cut(binds, '/// Replaces the bind table', '/// Starts the hook thread'),
    cut(binds, '/// the binds of the active submap', 'unsafe extern "system" fn keyboard_proc'),
    cut(dispatch, '/// Hyprland workspace argument', '/// `resizeactive'),
    cut('hypr/mod.rs', 'pub(crate) fn check_numbered_workspace_slot', '/// re-reads hyprland.conf'),
    '''#[derive(Clone, Copy)] enum CycleDirection { Next, Previous }
    #[derive(Clone, Debug, PartialEq)] enum SocketMessage {
        WorkspaceName(usize, usize, String), ContainerPadding(usize, usize, i32), WorkspacePadding(usize, usize, i32),
        WorkspaceLayout(usize, usize, DefaultLayout), Border(bool), BorderWidth(i32), BorderColour(WindowKind, u32, u32, u32),
        TogglePause, State, GlobalState, Stop,
        FocusWorkspaceNumber(usize), MoveContainerToWorkspaceNumber(usize), SendContainerToWorkspaceNumber(usize),
        FocusNamedWorkspace(String), MoveContainerToNamedWorkspace(String), SendContainerToNamedWorkspace(String),
        FocusLastWorkspace, MoveContainerToLastWorkspace, SendContainerToLastWorkspace,
        CycleFocusEmptyWorkspace(CycleDirection), CycleFocusWorkspace(CycleDirection),
        CycleMoveContainerToWorkspace(CycleDirection), CycleSendContainerToWorkspace(CycleDirection),
    }'''.replace('#[derive(Clone, Copy)]', '#[derive(Clone, Copy, Debug, PartialEq)]'),
    r'''#[test] fn defaults_are_opt_in_and_dispatch_the_exact_number() {
        NUMBERED.set(true);
        let config = HyprConf::parse_str("general:dynamic_numbered_workspaces = true", Path::new("."));
        LOAD_CONFIG
        let actual: Vec<_> = matching(Trigger::Key(0x39), ALT, false).into_iter()
            .map(|bind| { assert_eq!(bind.dispatcher, "workspace"); workspace_messages(&bind.arg, WorkspaceMode::Focus).unwrap() }).collect();
        assert_eq!(actual, vec![vec![SocketMessage::FocusWorkspaceNumber(8)]]);
        assert_eq!(matching(Trigger::Key(0x30), ALT, false)[0].arg, "10");
        assert!(matching(Trigger::Key(0x39), ALT | SHIFT, false).is_empty());
        *SUBMAP.write() = Some("resize".to_string());
        assert!(matching(Trigger::Key(0x39), ALT, false).is_empty());
        LOAD_OFF
        assert!(matching(Trigger::Key(0x39), ALT, false).is_empty());
    }

    #[test] fn resolved_explicit_binds_and_super_aliases_beat_numbered_defaults() {
        let config = HyprConf::parse_str("\
            bind = SUPER, 9, workspace, 3\n\
            bindr = aLt, CODE:18, exec, release-nine\n\
            bind = SUPER, 6, workspace, 7\n\
            bindi = CTRL, 5, exec, ignore-five\n\
            bindi = SUPER, 4, exec, ignore-four\n\
            submap = resize\n\
            bind = ALT, 8, exec, resize-eight\n", Path::new("."));
        assert!(set_binds(&alt_variants(&config.binds, true), true).is_empty());
        assert!(matching(Trigger::Key(0x39), ALT, false).is_empty());
        assert_eq!(matching(Trigger::Key(0x39), ALT, true)[0].arg, "release-nine");
        assert_eq!(matching(Trigger::Key(0x36), ALT, false)[0].arg, "7");
        assert_eq!(matching(Trigger::Key(0x35), ALT, false)[0].arg, "ignore-five");
        assert_eq!(matching(Trigger::Key(0x34), ALT, false).len(), 1);
        assert_eq!(matching(Trigger::Key(0x38), ALT, false)[0].arg, "8");
        *SUBMAP.write() = Some("resize".into());
        assert_eq!(matching(Trigger::Key(0x38), ALT, false)[0].arg, "resize-eight");
    }

    #[test] fn local_absolute_and_relative_dispatch_reject_unbounded_input() {
        NUMBERED.set(true);
        for input in ["0", "11", "-999999999", "+999999999", "e+999999999", "garbage"] {
            assert!(workspace_messages(input, WorkspaceMode::Focus).is_none(), "{input}");
        }
        assert_eq!(workspace_messages("10", WorkspaceMode::Focus), Some(vec![SocketMessage::FocusWorkspaceNumber(9)]));
    }''',
])
def methods(file, left, right):
    return re.sub(r'^\s*#\[tracing::instrument.*\]\n', '\n', cut(file, left, right), flags=re.MULTILINE)

monitor_range = (('    pub(crate) fn fresh_workspace(', '    pub fn move_container_to_workspace(') if has_display_layouts
                 else ('    pub fn ensure_workspace_count(', '    pub fn remove_workspaces('))
display_methods = {
    'MONITOR_LOOKUP': cut('window_manager.rs', '    pub fn monitor_idx_from_window(', '    pub fn monitor_idx_from_current_pos(')
        + (cut('window_manager.rs', '    fn monitor_idx_from_handle(', '    pub fn focused_workspace_idx(')
           if '    fn monitor_idx_from_handle(' in (src / 'window_manager.rs').read_text() else ''),
    'SWAP_METHOD': methods('window_manager.rs', '    pub fn update_focused_workspace_by_monitor_idx(', '    pub fn swap_focused_monitor(').rstrip().removesuffix('#[tracing::instrument(skip(self))]'),
    'RESTORE_METHOD': methods('window_manager.rs', '    pub fn apply_state(', '    pub fn reload_configuration(').rstrip().removesuffix('#[tracing::instrument]'),
    'SET_WORKSPACE_LAYOUT': methods('window_manager.rs', '    pub fn set_workspace_layout_default(', '    pub fn set_workspace_layout_custom<').rstrip().removesuffix('#[tracing::instrument(skip(self))]'),
} if has_display_layouts else dict.fromkeys(('MONITOR_LOOKUP', 'SWAP_METHOD', 'RESTORE_METHOD', 'SET_WORKSPACE_LAYOUT'), '')
fixture = Path(__file__).with_name('lifecycle.rs').read_text()
legacy_selection = 'fn select_numbered_workspace(' in (src / overview).read_text()
if legacy_selection:
    fixture = fixture.replace('.selection.unwrap()', '.numbered_selection.unwrap()')
# Run the production placement entrypoints/acknowledgement. Only native update_inner is held.
combined = 'launcher: Option<LauncherTile' in (src / 'workspace.rs').read_text()
if combined:
    tile = cut('workspace.rs', "struct LauncherTile<'a>", '#[allow(clippy::struct_field_names)]')
    # First-tile geometry is not used by the lifecycle fixture.
    if 'crate::dwindle_tree::PreparedSplit' in tile:
        fixture += '\nmod dwindle_tree { pub struct PreparedSplit; }\n'
    fixture += '\n#[derive(Clone, Copy)]\n' + tile
    fixture = fixture.replace('PARTIAL_PLACEMENTS',
        cut('workspace.rs','    pub(crate) fn update_overview_tiles(', '    pub(crate) fn project_launcher_tile(')
        + cut('workspace.rs','    pub(crate) fn update_launcher_tiles(', '    pub(crate) fn layout_rule('))
    # Read this guard from update_inner, not the earlier first-tile admission.
    update_inner = cut('workspace.rs', '    fn update_inner(', '        // Aether: a minimized')
    fixture = fixture.replace('INITIAL_CONFIG_CHECK', update_inner[update_inner.index('        if !INITIAL_CONFIGURATION_LOADED.load('):])
else:
    fixture = fixture.replace('PARTIAL_PLACEMENTS', '').replace('INITIAL_CONFIG_CHECK', '')
fixture = fixture.replace('WORKSPACE_UPDATE_METHODS',
    cut('workspace.rs', '    pub fn update(&mut self)', '    pub(crate) fn update_overview_tiles(')
    if has_display_layouts else 'fn update(&mut self) -> Result<()> { self.apply_layout_rules(); Ok(()) }')
for token, body in {
    'WORKSPACE_METHODS': cut('workspace.rs', '    pub fn is_empty(', '    pub fn contains_window(')
        + cut('workspace.rs', '    pub(crate) fn member_windows(', '    pub fn visible_windows(')
        + (cut('workspace.rs', '    pub(crate) fn set_explicit_layout(', '    pub fn load_static_config(') if has_display_layouts else '')
        + cut('workspace.rs', '    pub(crate) fn layout_rule(', '    fn update_inner('),
    'RESTORE_TRANSITIONS': (
        cut('workspace.rs', '    pub(crate) fn restore_focus_candidate(', '    pub(crate) fn layout_area(')
        + cut('workspace.rs', '    pub fn reintegrate_monocle_container(', '    pub fn cycle_monocle_container(')
        + cut('workspace.rs', '    pub fn reintegrate_maximized_window(', '\n    }') + '\n    }'
        if has_restore_transitions else 'fn reintegrate_monocle_container(&mut self) -> Result<()> { unreachable!() }'),
    'MONITOR_METHODS': (methods(monitor, *monitor_range).rstrip().removesuffix('#[tracing::instrument(skip(self))]')
        + methods(monitor, '    pub(crate) fn move_container_to_workspace_from(', '    pub fn update_focused_workspace(').rstrip().removesuffix('#[tracing::instrument(skip(self))]')).replace('Workspace::default()', 'fresh_workspace()'),
    'TIDY_METHOD': cut('window_manager.rs', '    pub fn tidy_dynamic_workspaces(', '    pub fn remove_focused_workspace('),
    **display_methods,
    'OVERVIEW_METHODS': cut(overview, '#[derive(Clone, Debug)]\npub struct WindowView', 'enum Job {')
        + cut(overview, '#[derive(Clone, Copy, Debug, PartialEq, Eq)]\nstruct WorkspaceRoute', '#[derive(Clone, Copy, Debug)]\nstruct DragSource')
        + cut(overview, 'fn accepts_drop(', 'fn select_numbered_workspace(' if legacy_selection else 'fn select_workspace(')
        # The layout-edit consumer has its own fixture; retain the real snapshot
        # and card projection declarations in this selection/retirement oracle.
        + cut(overview, 'fn snapshot(', 'fn commit_layout_edit('
              if 'fn commit_layout_edit(' in (src / overview).read_text()
              else '/// frame (no invisible resize borders)'),
    'OVERVIEW_FALLBACK': (cut(overview, 'fn fallback_tile(', '/// frame (no invisible resize borders)')
                          if 'fn commit_layout_edit(' in (src / overview).read_text() else ''),
    'IPC_TYPES': 'use crate::IDS_PER_MONITOR;\n' + cut(ipc, 'pub fn workspace_id(', '// ------------------------------------------------------------------------------------------------ model')
        # The JSON appearance parser is covered by the workspace-appearance fixture.
        + cut(ipc, '#[derive(Debug, Clone, PartialEq)]\npub struct Client', 'impl AppearanceSlot {' if has_appearance else '#[derive(Debug, Clone, Default, PartialEq)]\npub struct Model')
        + cut(ipc, '#[derive(Debug, Clone, Default, PartialEq)]\npub struct Model', 'fn rect_of('),
    'IPC_MEMBERSHIP': cut(ipc, '    pub fn ws_name(', '    // ---------------------------------------------------------------------------------------- JSON'),
    'IPC_EVENTS': cut(ipc, 'pub fn events_between(', '// -------------------------------------------------------------------------------------------- sockets'),
}.items():
    assert fixture.count(token) == 1, token
    fixture = fixture.replace(token, body)
source += '\n' + cut('modifier_drag_route.rs', '#[derive(Debug, Default)]', '#[derive(Debug, Copy, Clone, Eq, PartialEq)]')
source += '\n' + cut('modifier_drag_route.rs', 'pub(crate) fn unique_monitor_index(', '#[cfg(test)]')
source += '\n' + fixture
if 'prune_closed_windows(workspace)' in source:
    source += '\n' + cut('window_manager.rs', 'fn prune_closed_windows(', '\n}') + '\n}'
    if 'fn can_restore_from_state(' in (src / 'window.rs').read_text():
        source += '\n' + cut('window.rs', 'fn permanently_ignored_class(', '\n}') + '\n}'
        source += '\nimpl Window {\n' + cut('window.rs', '    pub(crate) fn can_restore_from_state(', '\n    }') + '\n    }\n}'
hypr_mod = 'hypr/mod.rs'
main_text = (src / hypr_mod).read_text()
new_defaults = cut(hypr_mod, 'fn workspace_gaps(', '// Preserve the last applied explicit bindings') if 'fn workspace_gaps(' in main_text else ''
legacy_load = 'fn apply_layouts(' in main_text
raw_default = cut('workspace.rs', 'impl Default for Workspace', '#[derive(Debug)]\npub enum WorkspaceWindowLocation')
fields = ['layout', 'layout_options', 'workspace_padding', 'container_padding']
initial = ''
for field in fields:
    match = re.search(r'^\s+' + field + r': (.*),$', raw_default, re.MULTILINE)
    assert match, field
    initial += f'    workspace.{field} = ' + match[1] + ';\n'
initial = initial.replace(' = Layout::', ' = core::Layout::')
after = ('    crate::apply_numbered_workspace_defaults(&mut workspace);\n'
         if 'crate::hypr::apply_numbered_workspace_defaults(&mut workspace);' in raw_default else '')
source += '\n' + Path(__file__).with_name('config-fixture.rs').read_text().replace('FRESH_DEFAULT_FIELDS', initial + after)
workspace_rules = 'hypr/rules.rs'
source = source.replace('WORKSPACE_RULE_PRODUCERS', '\n'.join([
    cut(workspace_rules, '#[derive(Debug, Clone, Default)]\npub struct WorkspaceRule', 'static RULES:'),
    cut(workspace_rules, 'pub fn parse_workspace_rules(', '/// the effects of the rules'),
    cut(workspace_rules, 'pub fn workspace_rule_messages()', 'pub(crate) fn has_workspace_rule('),
]))
source += '\n' + new_defaults + cut(hypr_mod, 'pub fn parse_colour(', 'static ALT_TOO:')
if has_display_layouts:
    source += '\n' + Path(__file__).with_name('ownership.rs').read_text()
source += '\n' + cut(hypr_mod, 'static NUMBERED_WORKSPACES:', 'fn workspace_gaps(')
source += '\n' + cut(hypr_mod, 'pub(crate) fn numbered_workspaces()', 'pub(crate) fn check_numbered_workspace_slot')
source += '\n' + cut(hypr_mod, 'pub fn reload(wm:', '/// `komorebi --hyprland`')
if has_display_layouts:
    startup_end = '    let mut commands = conf.exec_once' if 'let mut commands = conf.exec_once' in main_text else '    for command in &conf.exec_once'
    source += '\nfn startup_fixture(wm: Arc<Mutex<WindowManager>>, conf: HyprConf) {\n' + cut(hypr_mod, '    if let Err(error) = load(&wm, || conf.clone())', startup_end) + '}\n'
if legacy_load:
    source += '\n' + cut(hypr_mod, 'pub fn apply_layouts(', '/// Aether: windows the WM never tiles.')
source += '\nfn load_fixture(wm: &Arc<Mutex<WindowManager>>, conf: &HyprConf) -> Result<()> { ' + (
    'load(wm, conf)' if legacy_load else 'load(wm, || conf.clone()).map(|_| ())') + ' }\n'
source += '\n' + cut(hypr_mod, 'fn append_binds(', 'pub(crate) fn numbered_workspaces()')
source += '\nmod config_ipc { use super::*; pub(super) static WM: Mutex<Option<Arc<Mutex<WindowManager>>>> = Mutex::new(None);\n'
source += 'pub(super) fn request(cmd: &str, args: &str) -> String { match cmd {\n'
for command in ('reload', 'keyword'):
    source += cut(ipc, f'        "{command}" =>', '\n        }') + '\n        }\n'
source += '_ => unreachable!() } }\n'
has_fragment = 'fn apply_fragment(' in main_text
if has_fragment:
    # Enter eval_lua with the decoded hyprlua options, before WM lookup and admission.
    eval_body = cut(ipc, 'fn eval_lua(', '\n}')
    source += 'fn run_dispatch(_: &Arc<Mutex<WindowManager>>, _: &str, _: &str) -> Result<()> { unreachable!() }\n'
    source += 'pub(super) fn eval_options(conf: HyprConf) -> String {\n'
    source += eval_body[eval_body.index('    let Some(wm) = WM.lock()'):] + '\n}\n'
source += '}\n'
source = source.replace('RUN_COMMAND_BODY', cut('process_command.rs', 'pub fn run_command(', 'pub fn read_commands_tcp('))
source += '\n' + cut(hypr_mod, 'fn empty_layout_options()', '/// `togglesplit` / `resizeactive`')
source += '\n' + cut(hypr_mod, 'fn master_layout(', 'pub(crate) fn master_variant('
                     if 'fn master_variant(' in main_text else '/// `layoutmsg` on a master workspace')
cache = 'monitor_reconciliator/mod.rs'
if 'fn cached_monitors_fit_numbered_workspaces(' in (src / cache).read_text():
    cached_check = cut(cache, 'pub(crate) fn cached_monitors_fit_numbered_workspaces(', 'fn cached_ring_for_display<' if has_display_layouts else 'pub fn insert_in_monitor_cache(')
    source = source.replace('CACHED_CAPACITY_BODY', cached_check)
else:
    source = source.replace('CACHED_CAPACITY_BODY', '')
has_cache = 'struct MonitorCache {' in (src / cache).read_text()
if has_display_layouts and not has_cache:
    raise SystemExit('Pre-return-cache display-layout source: run the ownership fixture from its matching revision. For main without display_layout.rs the common host suite remains available.')
if has_cache:
    source += '\n' + cut(cache, 'type WindowOwners =', 'static MONITOR_CACHE:')
if has_display_layouts:
    source += '\n' + cut(cache, 'fn cached_ring_for_display<', 'fn attached_display_devices<')
    if 'pub(crate) enum DisplayPreferenceMatch' in (src / monitor).read_text():
        source += '\n' + cut(monitor, '#[derive(Clone, Copy)]\npub(crate) enum DisplayPreferenceMatch', 'impl Monitor {\n    pub fn new(')
    # Include the real startup producer as well as its notification consumer.
    source += '\nimpl WindowsApi {\n' + cut('windows_api.rs', '    pub(crate) fn monitor_device_ids(', '    pub fn enum_windows(') + '\n}\n'
    if 'fn refresh_live_display(' in (src / cache).read_text():
        source = source.replace('cached_ring_for_display(&cache, &manager.display_layout_inventory, &returned, scope)',
                                'cached_ring_for_display(&cache, &manager.display_layout_inventory, &returned)')
    source += '\n' + cut(cache, 'fn attached_display_devices<', 'pub fn listen_for_notifications(')
    # Run the complete production connection-change arm. Only enumerate/position
    # and window-side effects are adapted; all branching and cache adoption run.
    connection = cut(cache, '                tracing::debug!("handling display connection change notification");', '\n            }\n        }\n\n        notify_subscribers(')
    publication = cut(cache, '        notify_subscribers(\n            Notification {', '\n    }\n\n    Ok(())').replace('wm.as_ref().into()', '(&*wm).into()')
    source += '\n' + r'''
fn reconcile_fixture(wm_arc: &Mutex<WindowManager>, display_provider: impl Fn() -> std::vec::IntoIter<std::result::Result<win32_display_data::Device, win32_display_data::Error>> + Copy) -> Result<()> {
    'receiver: loop {
        let mut wm = wm_arc.lock();
        let initial_state = State::from(&*wm);
        let notification = ();
        'connection: { CONNECTION_BODY }
        PUBLISH_MONITOR
        break 'receiver;
    }
    Ok(())
}
'''.replace('PUBLISH_MONITOR', publication).replace('CONNECTION_BODY', connection.replace("continue 'receiver;", "break 'receiver;").replace('std::thread::sleep(std::time::Duration::from_secs(3));', ''))
for original, adapter in {
    'super::game_mode::active': 'game_mode::active',
    'super::lua::merge': 'lua::merge', 'super::ipc::IDS_PER_MONITOR': 'IDS_PER_MONITOR',
    'pub(super)': 'pub(crate)', 'super::numbered_workspaces': 'numbered_workspaces',
    'super::check_numbered_workspace_slot': 'check_numbered_workspace_slot', 'step > ipc::IDS_PER_MONITOR': 'step > IDS_PER_MONITOR',
    'color_eyre::eyre::bail!': 'bail!',
    'color_eyre::eyre::eyre!': 'format!',
    'crate::hypr::display_layout::': 'crate::display_layout::',
    'crate::hypr::refresh_display_layouts': 'refresh_display_layouts',
    'crate::hypr::refresh_cached_display_layout': 'refresh_cached_display_layout',
    'crate::monitor_reconciliator::monitor_index_for_observed_handle': 'monitor_index_for_observed_handle',

    'crate::monitor_reconciliator::record_duplicate_serials': 'record_duplicate_serials',
    'Result::is_ok': 'std::result::Result::is_ok', 'map(Result::unwrap)': 'map(std::result::Result::unwrap)',
    'Item = Result<win32_display_data': 'Item = std::result::Result<win32_display_data',
    'collect::<Result<Vec<_>, _>>()': 'collect::<std::result::Result<Vec<_>, _>>()',
    '&mut crate::monitor::Monitor': '&mut Monitor',
    'Option<crate::DefaultLayout>': 'Option<DefaultLayout>',
    'self.layout = Self::default().layout': 'self.layout = fresh_workspace().layout',
    '        LOAD_CONFIG\n': '        set_binds(&config.binds, config.dynamic_numbered_workspaces());\n',
    '        LOAD_OFF\n': '        set_binds(&[], false);\n',
}.items():
    source = source.replace(original, adapter)

selector = []
if sys.argv[1:2] == ['--ownership'] and len(sys.argv) <= 3:
    selector = [f'ownership_{sys.argv[2]}' if len(sys.argv) == 3 else 'ownership_']
elif sys.argv[1:] == ['--display-reload']:
    if not has_display_layouts:
        raise SystemExit('display reload tests require a source with hypr/display_layout.rs')
    selector = ['display_reload_']
elif sys.argv[1:] == ['--without-retirement-fence']:
    fence = ('if !self.shows_numbered_workspace(monitor_index, slot) {\n'
             '                let workspace = &mut self.workspaces_mut()[slot];\n'
             '                workspace.numbered_overview_identity = Default::default();')
    assert source.count(fence) == 1
    source = source.replace(fence, fence.rsplit('\n', 1)[0])
    selector = ['alt_pick_omits_holes_and_uses_an_exact_monitor_and_workspace_incarnation']
elif sys.argv[1:]:
    raise SystemExit(f'unknown arguments: {sys.argv[1:]}')

with tempfile.TemporaryDirectory(prefix='aether-numbered-') as tmp:
    path = Path(tmp) / 'host.rs'
    path.write_text(source)
    binary = Path(tmp) / 'host'
    cfg = (['--cfg', 'launcher_placement'] if combined else []) + (['--cfg', 'display_layouts'] if has_display_layouts else []) + (['--cfg', 'appearance'] if has_appearance else []) + (['--cfg', 'reconcile_cache'] if has_cache else [])
    if 'device_id: String,' in cut(ipc, 'pub struct Monitor {', '\n}'):
        cfg += ['--cfg', 'ipc_device_id']
    if has_restore_transitions:
        cfg += ['--cfg', 'restore_transitions']
    if has_fragment:
        cfg += ['--cfg', 'config_fragment']
    # Historical source controls used the global ID as the default name as well.
    if 'assert_eq!(m.ws_name(1, 1), "12")' in (src / ipc).read_text():
        cfg += ['--cfg', 'legacy_global_names']
    if has_display_layouts and 'display_scrolling_columns:' in (src / monitor).read_text():
        cfg += ['--cfg', 'display_columns']
    subprocess.run(['rustc', '--edition=2024', '-Awarnings', *cfg, '--test', str(path), '-o', str(binary)], check=True)
    raise SystemExit(subprocess.run([str(binary), '--test-threads=1', *selector]).returncode)
