"""Execute production WinEvent routing and low-level input with host boundaries."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

here = Path(__file__).resolve()
root = Path(os.environ.get('AETHER_PROBE_SOURCE', here.parents[2])) / 'aetherwm/komorebi/src'


def span(text, begin, end):
    start = text.index(begin)
    return text[start:text.index(end, start + len(begin))]


def item(text, declaration):
    start = text.index(declaration)
    closing = re.search(r'^    }$', text[start:], flags=re.M)
    assert closing is not None, declaration
    return text[start:start + closing.end()]


mapping = (root / 'window_manager_event.rs').read_text()
consume = (root / 'process_event.rs').read_text()
keys = (root / 'hypr/binds.rs').read_text()
callbacks = (root / 'windows_callbacks.rs').read_text()
command = (root / 'process_command.rs').read_text()
wm = (root / 'window_manager.rs').read_text()
reveal = (root / 'desktop_reveal.rs').read_text()
api = (root / 'windows_api.rs').read_text()
window = (root / 'window.rs').read_text()
workspace = (root / 'workspace.rs').read_text()
modern = 'fn resolve_top_level_observation' in consume
show = span(mapping, '            WinEvent::ObjectShow', '            WinEvent::SystemMoveSizeStart')
show += span(mapping, '            WinEvent::ObjectNameChange =>', '            _ => None,')
replace = span(command, '                    // Create a new wm from the config path',
               '                    // check if there are any bars')
# Keep real membership and owner admission; substitute only reaper/file publication.
reindex = span(wm, '    pub fn update_known_hwnds(', '        if self.known_hwnds != known_hwnds {')
reindex += '        self.known_hwnds = known_hwnds;\n    }'
track = item(wm, '    pub fn track_desktop_presentation_owners(')
monitor_follow = span(consume, '        // Make sure we have the most recently focused monitor', '        self.enforce_workspace_rules()?;')
if 'existing_workspace_placement.is_none()' in monitor_follow:
    # This fixture has no released launcher child; open-host.py separately
    # runs the matching production observation/placement with a live grant.
    monitor_follow = 'let existing_workspace_placement: Option<()> = None;\n' + monitor_follow
cursor_placement = span(consume, '                            // Only ordinary new windows follow the cursor.',
                        '                            let monitor = self.focused_monitor_idx();')
reconcile = span(consume, '                    // Check for potential `alt-tab` event',
                 '                    // Aether: a window komorebi has never seen grows in')
duplicates = span(consume, '                    // after enforce_workspace_rules() has run,',
                  '                    if proceed {\n                        let behaviour')
keyboard = span(keys, 'static HELD:', '/// mouse hook calls')
keyboard += span(keys, 'fn held_mods(', '/// Hyprland key name')
keyboard += span(keys, 'unsafe extern "system" fn keyboard_proc(', '/// not a tool/no-activate window')
if 'fn route_overview_layout(' in keys:
    # Desktop app attribution runs with no overview owner. Keep the real
    # keyboard hook and queue policy; the layout consumer has a separate fixture.
    keyboard += '\nfn route_overview_layout(_: &Bind, _: bool, _: Option<u64>) -> Option<u64> { None }\n'
    keyboard += span(keys, 'fn queue_key(', 'fn inject_mask(')
subscriber = span(mapping, '    pub(crate) fn subscriber_event(', '    pub fn from_win_event(')
subscriber = '\n'.join(l for l in subscriber.splitlines() if not any(
    event in l for event in ('Self::ModifierDragEnd', 'Self::OverviewDrop')
))
needs = item(consume, '    fn needs_reconciliation(')
if modern:
    needs += '\n' + item(consume, '    fn needs_reconciliation_at(')
    observation = callbacks[callbacks.index('fn observe_top_level('):]
    if 'event_time: u32' not in observation:
        observation = observation.replace('fn observe_top_level(', 'fn observe_top_level_untimed(', 1) + '''
fn observe_top_level(event: WindowManagerEvent, child: i32, _: u32, _: impl FnOnce() -> u64) -> WindowManagerEvent {
    observe_top_level_untimed(event, child)
}
'''
    helper = span(consume, '    fn resolve_top_level_observation(', '    /// Checks if this window')
    if '    fn remove_event_window(' not in helper:
        # Old event consumed both animated close and command Unmanage through
        # this same branch. Wrap exactly its body for the shared test boundary.
        old = span(consume, '            WindowManagerEvent::Destroy(_, window) | WindowManagerEvent::Unmanage(window) => {\n',
                   '            WindowManagerEvent::Minimize(_, window) => {').splitlines()[1:-1]
        helper += '\n    fn remove_event_window(&mut self, _: WindowManagerEvent, window: Window) -> Result<()> {\n' + '\n'.join(old) + '\n        Ok(())\n    }'
    scope = span(consume, '        let _activation = match event', '        if let WindowManagerEvent::DesktopRevealSettled')
    resolve = span(consume, '        let Some((event, first_show, owned_foreground))', '        if let WindowManagerEvent::Hide')
    setup_mode = 'pub fn set_mode(value: bool) { MANAGED_PRESENTATION.store(value, Ordering::Release); }'
    compatibility = 'fn seed_old_receipt(_: isize, _: u32) {}'
else:
    # Keep b97's one-shot tag and consumer. The adapter exposes a shared test entry.
    observation = callbacks[callbacks.index('fn attribute_desktop_show('):] + '''
fn observe_top_level(event: WindowManagerEvent, child: i32, tick: u32, _: impl FnOnce() -> u64) -> WindowManagerEvent {
    attribute_desktop_show(event, child, tick)
}
'''
    helper, scope = '    fn remove_event_window(&mut self, _: WindowManagerEvent, _: Window) -> Result<()> { Ok(()) }', ''
    resolve = span(consume, '        if let WindowManagerEvent::DesktopPassiveShow', '        if let WindowManagerEvent::Hide')
    setup_mode = '''pub fn set_mode(_: bool) {}
pub fn route_changed() {}
pub fn stale_repair_ticket(_: isize, _: (u32, u32)) -> std::sync::Arc<AtomicBool> {
    std::sync::Arc::new(AtomicBool::new(true))
}'''
    receipt_path = json.dumps(str(root / 'desktop_show.rs'), ensure_ascii=False)
    compatibility = f'#[path = {receipt_path}] mod desktop_show;' + '''
fn seed_old_receipt(hwnd: isize, tick: u32) {
    let receipt = desktop_show::begin(hwnd, OWNER.get(), tick);
    desktop_show::finish(receipt, tick, true);
}
'''
real_reveal = reveal[:reveal.index('#[derive(Debug)]\npub(crate) struct DisplayRoute')]
real_reveal = '\n'.join(line for line in real_reveal.splitlines() if not line.startswith('//!'))
focus_path = json.dumps(str(root / 'desktop_foreground.rs'), ensure_ascii=False)
lane_path = json.dumps(str(root / 'placement_lane.rs'), ensure_ascii=False)
presentation_api = '\n'.join(item(api, marker) for marker in (
    '    fn reserve_visibility(', '    fn stale_repair_should_run(',
    '    pub(crate) fn live_repair_foreground(',
) if marker in api)
if not modern:
    presentation_api = '''fn reserve_visibility(hwnd: isize, _: Option<(u32,u32)>, inline: bool,
        write: impl FnOnce() + Send + 'static) -> impl FnOnce() {
        placement_lane::reserve(hwnd, inline, write)
    }'''
close = item(window, '    pub fn close(self)')
if '    pub(crate) fn close_with_unmanage(' in window:
    close += '\n' + item(window, '    pub(crate) fn close_with_unmanage(')
startup = span(consume, '        if let WindowManagerEvent::Show(_, window) = event\n            && window.closes_at_app_start()',
               '        // Aether: SystemMinimizeEnd') if modern else ''
deferred = span(consume, '        self.recheck_deferred_presentation();', '        let Some((event, first_show, owned_foreground))') \
    if '        self.recheck_deferred_presentation();' in consume else ''
fixture = here.with_name('input-event-fixture.rs').read_text()
parts = {'SHOW_MAPPING': show, 'MONITOR_FOLLOW': monitor_follow, 'CURSOR_PLACEMENT': cursor_placement, 'RECONCILE': reconcile,
         'DUPLICATE_GUARD': duplicates, 'KEYBOARD': keyboard, 'OBSERVATION': observation,
         'CONSUMER_HELPERS': helper, 'ACTIVATION_SCOPE': scope, 'RESOLVE': resolve,
         'NEEDS': needs, 'PERFORM': item(consume, '    pub(crate) fn perform_reconciliation(' if '    pub(crate) fn perform_reconciliation(' in consume else '    fn perform_reconciliation('),
         'SUBSCRIBER_MAP': subscriber, 'REVEAL': real_reveal + '\n' + setup_mode,
         'FOREGROUND': f'#[path = {focus_path}] mod desktop_foreground;', 'PREDECESSOR': compatibility,
         'LANE': f'#[path = {lane_path}] mod placement_lane;', 'PRESENTATION_API': presentation_api,
         'STALE_REPAIR_ARG': 'true,' if 'stale_repair: bool' in presentation_api else '',
         'VISIBILITY_CALLBACK_ARG': '_' if 'write: impl FnOnce(Option<' in presentation_api else '',
         'NATIVE_PLACEMENT': span(api, 'fn native_placement<T>(', 'fn submit_placement('),
         'CLOSE': close, 'STARTUP_CLOSE': startup, 'DEFERRED': deferred,
         'REPLACE_CONFIGURATION': replace, 'PRESENTATION_REINDEX': reindex + '\n' + track,
         'RELEASE_ADMISSION': span(consume, '        let explicit_release =', '        let mut rule_debug = RuleDebug::default();')
             if '        let explicit_release =' in consume else '',
         'MONOCLE_POLICY': item(workspace, '    pub(crate) fn presented_monocle(') if 'fn presented_monocle(' in workspace else ''}
for marker in parts:
    assert fixture.count(f'/* {marker} */') == 1, marker
fixture = re.sub(r'/\* ([A-Z_]+) \*/', lambda m: parts[m[1]] if m[1] in parts else m[0], fixture)
rustc = shutil.which('rustc')
args = [rustc] if rustc else ['rustup', 'run', 'stable', 'rustc']
with tempfile.TemporaryDirectory(prefix='aether-managed-presentation-') as tmp:
    src = Path(tmp) / 'fixture.rs'
    dst = Path(tmp) / ('test.exe' if os.name == 'nt' else 'test')
    src.write_text(fixture)
    repair_probe = ['--cfg', 'repair_foreground_probe'] if 'fn live_repair_foreground(' in api else []
    subprocess.run([*args, '--edition=2024', '--test', '-Awarnings', *repair_probe, str(src), '-o', str(dst)], check=True, timeout=30)
    raise SystemExit(subprocess.run([str(dst), '--test-threads=1', *sys.argv[1:]], timeout=15).returncode)
