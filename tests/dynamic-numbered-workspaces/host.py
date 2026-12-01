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
source = '\n'.join([
    'use std::path::{Path, PathBuf}; use std::collections::BTreeMap;',
    'mod lua { pub fn merge(_: &std::path::Path, _: &mut super::HyprConf) { unreachable!() } }',
    'mod glob { pub fn glob(_: &str) -> Result<Vec<Result<std::path::PathBuf, ()>>, ()> { unreachable!() } }',
    'mod tracing { macro_rules! warning { ($($t:tt)*) => {} } pub(crate) use warning as warn; pub(crate) use warning as info; }',
    'use hypr::ipc;',
    cut(conf, '#[derive(Debug, Clone, Default, PartialEq)]', '#[cfg(test)]'),
    cut(binds, 'const SHIFT:', 'enum Job'),
    cut(binds, 'fn mod_bits(', '/// Replaces the bind table'),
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
        ContainerPadding(usize, usize, i32), WorkspacePadding(usize, usize, i32),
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

fixture = Path(__file__).with_name('lifecycle.rs').read_text()
for token, body in {
    'WORKSPACE_METHODS': cut('workspace.rs', '    pub fn is_empty(', '    pub fn contains_window(')
        + cut('workspace.rs', '    pub(crate) fn member_windows(', '    pub fn visible_windows('),
    'MONITOR_METHODS': (methods(monitor, '    pub fn ensure_workspace_count(', '    pub fn remove_workspaces(')
        + methods(monitor, '    pub(crate) fn move_container_to_workspace_from(', '    pub fn update_focused_workspace(').rstrip().removesuffix('#[tracing::instrument(skip(self))]')).replace('Workspace::default()', 'fresh_workspace()'),
    'TIDY_METHOD': cut('window_manager.rs', '    pub fn tidy_dynamic_workspaces(', '    pub fn remove_focused_workspace('),
    'OVERVIEW_METHODS': cut(overview, '#[derive(Clone, Debug)]\npub struct WindowView', 'enum Job {')
        + cut(overview, '#[derive(Clone, Copy, Debug, PartialEq, Eq)]\nstruct WorkspaceRoute', '#[derive(Clone, Copy, Debug)]\nstruct DragSource')
        + cut(overview, 'fn accepts_drop(', 'fn select_numbered_workspace(')
        # The layout-edit consumer has its own fixture; retain the real snapshot
        # and card projection declarations in this selection/retirement oracle.
        + cut(overview, 'fn snapshot(', 'fn commit_layout_edit('
              if 'fn commit_layout_edit(' in (src / overview).read_text()
              else '/// frame (no invisible resize borders)'),
    'OVERVIEW_FALLBACK': (cut(overview, 'fn fallback_tile(', '/// frame (no invisible resize borders)')
                          if 'fn commit_layout_edit(' in (src / overview).read_text() else ''),
    'IPC_TYPES': 'use crate::IDS_PER_MONITOR;\n' + cut(ipc, 'pub fn workspace_id(', '// ------------------------------------------------------------------------------------------------ model')
        + cut(ipc, '#[derive(Debug, Clone, PartialEq)]\npub struct Client', 'fn rect_of('),
    'IPC_MEMBERSHIP': cut(ipc, '    pub fn ws_name(', '    // ---------------------------------------------------------------------------------------- JSON'),
    'IPC_EVENTS': cut(ipc, 'pub fn events_between(', '// -------------------------------------------------------------------------------------------- sockets'),
}.items():
    assert fixture.count(token) == 1, token
    fixture = fixture.replace(token, body)
source += '\n' + cut('modifier_drag_route.rs', '#[derive(Debug, Default)]', '#[derive(Debug, Copy, Clone, Eq, PartialEq)]')
source += '\n' + cut('modifier_drag_route.rs', 'pub(crate) fn unique_monitor_index(', '#[cfg(test)]')
source += '\n' + fixture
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
source += '\n' + new_defaults + cut(hypr_mod, 'pub fn parse_colour(', 'static ALT_TOO:')
source += '\n' + cut(hypr_mod, 'static NUMBERED_WORKSPACES:', 'fn workspace_gaps(')
source += '\n' + cut(hypr_mod, 'pub(crate) fn numbered_workspaces()', 'pub(crate) fn check_numbered_workspace_slot')
source += '\n' + cut(hypr_mod, 'pub fn reload(wm:', '/// `komorebi --hyprland`')
if legacy_load:
    source += '\n' + cut(hypr_mod, 'pub fn apply_layouts(', '/// Aether: windows the WM never tiles.')
source += '\nfn load_fixture(wm: &Arc<Mutex<WindowManager>>, conf: &HyprConf) -> Result<()> { ' + (
    'load(wm, conf)' if legacy_load else 'load(wm, || conf.clone())') + ' }\n'
source += '\n' + cut(hypr_mod, 'fn append_binds(', 'pub(crate) fn numbered_workspaces()')
source += '\nmod config_ipc { use super::*; pub(super) static WM: Mutex<Option<Arc<Mutex<WindowManager>>>> = Mutex::new(None);\n'
source += 'pub(super) fn request(cmd: &str, args: &str) -> String { match cmd {\n'
source += cut(ipc, '        "reload" =>', '        "descriptions" =>')
source += '_ => unreachable!() } } }\n'
source = source.replace('RUN_COMMAND_BODY', cut('process_command.rs', 'pub fn run_command(', 'pub fn read_commands_tcp('))
source += '\n' + cut(hypr_mod, 'fn empty_layout_options()', '/// `togglesplit` / `resizeactive`')
source += '\n' + cut(hypr_mod, 'fn master_layout(', 'pub(crate) fn master_variant('
                     if 'fn master_variant(' in main_text else '/// `layoutmsg` on a master workspace')
cache = 'monitor_reconciliator/mod.rs'
if 'fn cached_monitors_fit_numbered_workspaces(' in (src / cache).read_text():
    cached_check = cut(cache, 'pub(crate) fn cached_monitors_fit_numbered_workspaces(', 'pub fn insert_in_monitor_cache(')
    source = source.replace('CACHED_CAPACITY_BODY', cached_check)
else:
    source = source.replace('CACHED_CAPACITY_BODY', '')
for original, adapter in {
    'super::lua::merge': 'lua::merge', 'super::ipc::IDS_PER_MONITOR': 'IDS_PER_MONITOR',
    'pub(super)': 'pub(crate)', 'super::numbered_workspaces': 'numbered_workspaces',
    'super::check_numbered_workspace_slot': 'check_numbered_workspace_slot', 'step > ipc::IDS_PER_MONITOR': 'step > IDS_PER_MONITOR',
    'color_eyre::eyre::bail!': 'bail!',
    '        LOAD_CONFIG\n': '        set_binds(&config.binds, config.dynamic_numbered_workspaces());\n',
    '        LOAD_OFF\n': '        set_binds(&[], false);\n',
}.items():
    source = source.replace(original, adapter)

selector = []
if sys.argv[1:] == ['--without-retirement-fence']:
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
    subprocess.run(['rustc', '--edition=2024', '-Awarnings', '--test', str(path), '-o', str(binary)], check=True)
    raise SystemExit(subprocess.run([str(binary), '--test-threads=1', *selector]).returncode)
