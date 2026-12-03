#!/usr/bin/env python3
"""Run the shipping reservation/load/release routes with held native effects, without Windows."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


args = argparse.ArgumentParser(description=__doc__)
args.add_argument('--source', type=Path, default=Path(__file__).resolve().parents[2])
args.add_argument('--retirement', action='store_true', help='run the event-consumer and reversible quit rendezvous')
args.add_argument('--numbered', action='store_true', help='run the fixed-number capacity and previous-route cases')
options = args.parse_args()
if options.numbered and options.retirement:
    args.error('--numbered and --retirement exercise separate scenarios')
root = options.source.resolve() / 'aetherwm/komorebi/src'


def cut(path, start, end):
    text = (root / path).read_text()
    left = text.index(start)
    right = text.index(end, left + len(start))
    return text[left:right].rstrip()


launcher = 'hypr/launch_workspace.rs'
launcher_text = (root / launcher).read_text()
reservation_start = '#[derive(Clone, Copy, PartialEq, Eq)]\nstruct ForegroundWitness' if 'struct ForegroundWitness' in launcher_text else 'fn reserve('
fixture = Path(__file__).with_name('reservation-fixture.rs').read_text()
sections = {
    'POLICY_PATH': json.dumps(str(root / 'hypr/launch_workspace_policy.rs')),
    'IDENTITY_PATH': json.dumps(str(root / 'modifier_drag_route.rs')),
    'LOCATION_CODE': cut(launcher, 'fn location(', 'fn reply('),
    'RESERVATION_CODE': cut(launcher, reservation_start, next(marker for marker in (
        '\npub(crate) fn exact_window_monitor(', '\nfn exact_window_monitor(', '\nfn placed_window(',
    ) if marker in launcher_text)),
    'RELEASE_CODE': cut(launcher, '    let released = receive_line(', '    drop(custody);'),
    'MANAGER_MONITOR': cut('window_manager.rs', '    pub fn focus_monitor(', '    pub fn monitor_idx_from_window('),
    'MANAGER_WORKSPACE': cut('window_manager.rs', '    pub fn focus_workspace(', '    #[tracing::instrument(skip(self))]\n    pub fn monitor_workspace_index_by_name('),
    'MONITOR_LOAD': cut('monitor.rs', '    pub fn load_focused_workspace(', '    /// Updates the `globals` field of all workspaces'),
    'MONITOR_FOCUS': cut('monitor.rs', '    pub fn focus_workspace(', '    pub fn update_focused_workspace('),
    'WORKSPACE_RESTORE': cut('workspace.rs', '    pub fn restore(', '    pub(crate) fn layout_area('
                             if 'fn layout_area(' in (root / 'workspace.rs').read_text() else '    pub fn update('),
    'QUIT_INGRESS': cut('quit.rs', '#[derive(Debug, Clone, Copy, PartialEq, Eq)]', '// Seal ordinary visibility'),
    'RETIREMENT_FIXTURE': '',
}
if options.retirement:
    event_text = (root / 'process_event.rs').read_text()
    if '\nfn run_event_loop(' in event_text:
        listener = cut('process_event.rs', '\nfn run_event_loop(', '\nfn dispatch_event(')
    else:
        listener = '''fn run_event_loop(wm: &Mutex<WindowManager>, receiver: crossbeam_channel::Receiver<WindowManagerEvent>,
                retirements: crossbeam_channel::Receiver<Retirement>, _: crossbeam_channel::Receiver<()>) {
''' + cut('process_event.rs', '        loop {\n            // Apply already-queued', '    });\n}') + '\n}'
        listener = listener.replace('dispatch_event(&wm, event)', 'dispatch_event(wm, event)')
    reopen = cut('window_manager.rs', '            quit::resume_after_failed_restore();', '            return false;')
    wake = cut(launcher, 'fn retirement_wake_channel(', 'fn filetime(') if 'fn retirement_wake_channel(' in launcher_text else '''fn retirement_wake_receiver() -> crossbeam_channel::Receiver<()> { crossbeam_channel::never() }
pub(crate) fn wake_retirements() {}'''
    retirement = Path(__file__).with_name('retirement-fixture.rs').read_text()
    for marker, value in [('ACTUAL_LISTENER', listener), ('REOPEN_AFTER_REFUSAL', reopen), ('RESUME_WAKE', wake)]:
        assert retirement.count(marker) == 1, marker
        retirement = retirement.replace(marker, value)
    sections['RETIREMENT_FIXTURE'] = retirement
for marker, code in sections.items():
    assert fixture.count(marker) == 1, marker
    fixture = fixture.replace(marker, code)

if options.numbered:
    numbered = Path(__file__).with_name('numbered-reservation.rs').read_text()
    # Keep the original off-mode fixture and cases unchanged. Rebind just the
    # selected mode and expose the real Monitor admission predicate if present.
    fixture = fixture.replace('pub fn numbered_workspaces() -> bool { false }',
                              'pub fn numbered_workspaces() -> bool { true }')
    fixture = fixture.replace('unreachable!("numbered workspaces disabled in this fixture")', '()')
    fixture += '\n' + numbered

if 'numbered_temporary_workspace_available(' in launcher_text:
    body = cut('monitor.rs', '    pub(crate) fn retains_numbered_workspace(', '    pub(crate) fn settle_numbered_workspaces(')
    body = body.replace('crate::hypr::ipc::', 'crate::').replace('crate::hypr::rules::', 'crate::rules::')
    body = body.replace('crate::hypr::launch_workspace::owns_numbered_workspace', 'owns_numbered_workspace')
    body = body.replace('crate::hypr::special::overlays_monitor(monitor_index, self.id)', 'CANVAS.get().is_some_and(|(index, _)| index == monitor_index)')
    body = body.replace('crate::animation::workspace::is_switching_workspace(self.id)', 'false')
    fixture += '\nimpl Monitor {\n' + body + '\n}\n'
    fixture += cut(launcher, 'pub(crate) fn owns_numbered_workspace(', 'fn pid_of(')
    fixture = fixture.replace('super::numbered_workspaces()', 'crate::hypr::numbered_workspaces()')
    fixture = fixture.replace('struct Reveal;', 'struct Reveal; impl Reveal { fn is_active(&self) -> bool { false } }')
    fixture = fixture.replace('struct Workspace {', 'struct Workspace { numbered_persistent: bool,')
    fixture += '\nstruct MatchingRule { monitor_index: usize, workspace_index: usize }\n'
    fixture += 'static WORKSPACE_MATCHING_RULES: std::sync::LazyLock<MatchingRules> = std::sync::LazyLock::new(|| MatchingRules(Mutex::new(Vec::new())));\n'
    fixture += 'struct MatchingRules(Mutex<Vec<MatchingRule>>);\n'
    fixture += 'impl MatchingRules { fn lock(&self) -> std::sync::MutexGuard<\'_ , Vec<MatchingRule>> { self.0.lock().unwrap() } }\n'

with tempfile.TemporaryDirectory(prefix='launcher-reservation-') as tmp:
    source = Path(tmp) / 'fixture.rs'
    binary = Path(tmp) / ('reservation.exe' if os.name == 'nt' else 'reservation')
    if options.retirement:
        project = Path(tmp)
        (project / 'Cargo.toml').write_text(
            '[package]\nname="aether-retirement-host"\nversion="0.0.0"\nedition="2024"\n'
            '[lib]\npath="fixture.rs"\n[dependencies]\ncrossbeam-channel="=0.5.15"\ncrossbeam-utils="=0.8.21"\n'
            '[lints.rust]\nunexpected_cfgs = { level = "warn", check-cfg = ["cfg(retirement_probe)"] }\n'
        )
        source.write_text(fixture)
        env = os.environ | {'RUSTFLAGS': '--cfg retirement_probe', 'CARGO_TARGET_DIR': str(project / 'target')}
        raise SystemExit(subprocess.run(['cargo', 'test', '--offline', '--manifest-path', str(project / 'Cargo.toml'),
                                         '--lib', '--', '--test-threads=1', 'retirement::'], env=env, timeout=50).returncode)
    source.write_text(fixture)
    compiler = os.environ.get('RUSTC') or shutil.which('rustc')
    rustc = [compiler] if compiler else ['rustup', 'run', 'stable', 'rustc']
    subprocess.run([*rustc, '--edition=2024', '--test', str(source), '-o', str(binary)], check=True, timeout=30)
    subprocess.run([str(binary), '--nocapture', '--test-threads=1',
                    'numbered_schedule::' if options.numbered else 'schedule::'], check=True, timeout=20)
