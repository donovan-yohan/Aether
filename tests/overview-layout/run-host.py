#!/usr/bin/env python3
"""Exercise shipping overview input admission, edit consumer and tile math on the host."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SRC = ROOT / 'aetherwm/komorebi/src'


def source(path):
    return (SRC / path).read_text(encoding='utf-8')


def cut(text, start, end):
    first = text.index(start)
    return text[first:text.index(end, first + len(start))]


def item(text, declaration):
    item_text = text[text.index(declaration):]
    indent = declaration[:len(declaration) - len(declaration.lstrip())]
    closing = re.search(r'^' + indent + r'} *$', item_text, re.MULTILINE)
    assert closing is not None, declaration
    return item_text[:closing.end()]


ov, ws, hypr, binds, niri, dwindle = map(source, (
    'overview.rs', 'workspace.rs', 'hypr/mod.rs', 'hypr/binds.rs', 'niri.rs', 'dwindle_tree.rs',
))
native_tests = ov[ov.index('mod edit_tests {'):]
parts = {
    'OVERVIEW': cut(ov, '#[derive(Clone, Debug)]\npub struct WindowView', 'enum Job')
    + cut(ov, '/// Only resolved keyboard bindings', '#[derive(Clone, Copy, Debug)]\nstruct DragSource')
    + cut(ov, 'fn accepts_drop(', 'fn select_workspace(')
    + cut(ov, 'fn snapshot(', '/// frame (no invisible resize borders)'),
    'KEY_ADMISSION': cut(binds, 'fn route_overview_layout(', 'fn inject_mask('),
    'KEY_HOOK': cut(binds, 'static HELD:', '/// mouse hook calls')
    + cut(binds, 'fn held_mods(', '/// Hyprland key name')
    + cut(binds, 'fn matching(', '/// not a tool/no-activate window'),
    'LAYOUTS': cut(ws, '    pub(crate) fn layout_area(', '    fn animate_scroll(')
    + item(ws, '    fn decorate_tile(')
    + cut(ws, '    pub(crate) fn layout_rule(', '    fn update_inner(')
    + cut(ws, '    pub(crate) fn effective_layout_options(', '    pub fn hide(')
    + cut(ws, '    fn constrain_arrangement_resize(', '    pub fn new_monocle_container('),
    'LAUNCHER_PROJECTION': item(ws, '    pub(crate) fn project_launcher_tile('),
    'THRESHOLD': item(ws, 'fn resolve_threshold_match('),
    'ASSIGN': item(source('window_manager.rs'), '    pub(crate) fn assign_default_layout('),
    'SET_EXPLICIT_LAYOUT': item(ws, '    pub(crate) fn set_explicit_layout('),
    'SET_LAYOUT_BASE': item(ws, '    pub(crate) fn set_layout_base('),
    'DISPLAY_LAYOUT_SOURCE': source('hypr/display_layout.rs'),
    'LAYOUT_ACTIONS': cut(hypr, 'fn dwindle_chain_split(', 'fn with_main_ratio(')
    + cut(hypr, 'pub(crate) fn master_variant(', '/// `layoutmsg` on a master workspace'),
    'SETLAYOUT': cut(source('hypr/dispatch.rs'), '        "setlayout" =>', '        "exit" =>'),
    'DWINDLE': dwindle,
    'NIRI': cut(niri, 'static CENTER_ONCE:', 'pub fn set_mode(')
    + item(niri, 'pub fn config()') + '\n' + cut(niri, 'pub fn columns(', '// ------------------------------------------------------------------ niri\'s actions'),
    'ROUTE_PATH': json.dumps(str(SRC / 'modifier_drag_route.rs'), ensure_ascii=False),
    'NATIVE_PURE_TESTS': cut(native_tests, '    const BOUNDS:', '    struct FixtureForeground(')
    + cut(native_tests, '    #[test]\n    fn only_known_layout', '\n}\n\n#[cfg(test)]'),
}
fixture = (HERE / 'fixture.rs').read_text(encoding='utf-8')
fixture = re.sub(r'/\* ([A-Z_]+) \*/', lambda match: parts[match[1]], fixture)
with tempfile.TemporaryDirectory(prefix='aether-overview-layout-') as tmp:
    stage = Path(tmp)
    (stage / 'fixture.rs').write_text(fixture, encoding='utf-8')
    layouts = json.dumps(str(ROOT / 'aetherwm/komorebi-layouts'), ensure_ascii=False)
    (stage / 'Cargo.toml').write_text(
        '[package]\nname="aether-overview-layout-host"\nversion="0.0.0"\nedition="2024"\n'
        '[lib]\npath="fixture.rs"\n[dependencies]\ncolor-eyre="=0.6.5"\nparking_lot="=0.12.5"\n'
        'uuid={version="=1.23.1",features=["v4"]}\n'
        f'komorebi-layouts={{path={layouts}}}\n', encoding='utf-8',
    )
    env = os.environ | {'CARGO_TARGET_DIR': os.environ.get('AETHER_OVERVIEW_HOST_TARGET', str(stage / 'target'))}
    subprocess.run(['cargo', 'test', '--offline', '--manifest-path', str(stage / 'Cargo.toml'),
                    '--lib', '--', 'overview_edit::', 'dwindle_tree::refused_launcher_split_restores_exact_prior_geometry',
                    '--test-threads=1'], env=env, check=True)
