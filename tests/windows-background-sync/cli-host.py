#!/usr/bin/env python3
"""Exercise CLI command and commit against disposable files without palette/system hooks."""
import argparse
import ast
from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from types import SimpleNamespace
import unittest

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
CLI = ROOT / 'cli/src/caelestia'


def production_nodes(path):
    if os.environ.get('AETHER_BACKGROUND_CLI_BASELINE'):
        rev = os.environ['AETHER_BACKGROUND_CLI_BASELINE']
        source = subprocess.check_output(['git', 'show', f'{rev}:{(CLI / path).relative_to(ROOT)}'], cwd=ROOT, text=True)
    else:
        source = (CLI / path).read_text()
    return ast.parse(source, filename=str(CLI / path)).body


def load_function(path, name, env):
    node = next(n for n in production_nodes(path) if getattr(n, 'name', None) == name)
    exec(compile(ast.Module(body=[node], type_ignores=[]), str(CLI / path), 'exec'), env)
    return env[name]


class CommitTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix='background-cli-')
        self.addCleanup(temp.cleanup)
        base = Path(temp.name).resolve()
        self.path = base / 'missing' / 'path.txt'
        self.selection = base / 'té st.png'
        self.selection.write_bytes(b'still fixture')
        self.alias = base / 'alias.png'
        self.alias.symlink_to(self.selection)
        scheme = SimpleNamespace(name='fixture', mode='dark', colours={}, update_colours=lambda: None)
        self.env = {
            'os': os, 'Path': Path, 'Namespace': argparse.Namespace, 'tempfile': tempfile, 'json': json,
            'Image': Image, 'shutil': shutil,
            'wallpaper_path_path': self.path, 'wallpaper_link_path': self.path.parent / 'current',
            'wallpaper_thumbnail_path': self.path.parent / 'thumbnail.jpg', 'wallpapers_cache_dir': base / 'cache',
            'is_animated': lambda path: False, 'is_valid_wallpaper': lambda path: path.is_file(),
            'compute_hash': lambda path: 'fixture', 'get_thumb': lambda wall, cache: wall,
            'get_config': lambda: {}, 'get_scheme': lambda: scheme, 'apply_colours': lambda *args: None,
            'get_colours_for_wall': lambda *args: {'preview': True},
        }
        load_function('utils/paths.py', 'atomic_write', self.env)
        load_function('utils/wallpaper.py', 'import_picture', self.env)
        load_function('utils/wallpaper.py', 'set_wallpaper', self.env)
        self.command = load_function('subcommands/wallpaper.py', 'Command', self.env)

    def run_command(self, **overrides):
        args = {'file': str(self.alias), 'no_smart': True, 'commit_receipt': True, 'print': None, 'prefer': []}
        args.update(overrides)
        self.stdout = io.StringIO()
        with redirect_stdout(self.stdout):
            self.command(argparse.Namespace(**args)).run()
        return self.stdout.getvalue()

    def test_first_commit_creates_path_and_receipt_binds_selection_to_canonical_path(self):
        self.assertFalse(self.path.parent.exists())
        line = self.run_command().strip()
        self.assertEqual(self.path.read_text(), str(self.selection))
        prefix = 'AETHER_WALLPAPER_COMMIT '
        self.assertTrue(line.startswith(prefix), line)
        self.assertEqual(json.loads(line[len(prefix):]), {'selected': str(self.alias), 'path': str(self.selection)})

    def test_preferred_picture_receipt_uses_imported_copy_and_original_request(self):
        picture = self.selection.parent / 'TranscodedWallpaper'
        Image.new('RGB', (2, 2), 'blue').save(picture, format='PNG')
        line = self.run_command(prefer=[str(self.selection), str(picture)]).strip()
        imported = self.path.parent / 'windows.png'
        self.assertEqual(imported.read_bytes(), picture.read_bytes())
        self.assertEqual(self.path.read_text(), str(imported))
        self.assertEqual(json.loads(line.removeprefix('AETHER_WALLPAPER_COMMIT ')),
                         {'selected': str(self.alias), 'path': str(imported)})

    def test_palette_failure_preserves_existing_path_and_emits_no_receipt(self):
        self.path.parent.mkdir()
        self.path.write_text('older setting')

        def denied(*args):
            raise PermissionError('controlled palette failure')

        self.env['apply_colours'] = denied
        with self.assertRaisesRegex(PermissionError, 'controlled palette failure'):
            self.run_command()
        self.assertEqual(self.path.read_text(), 'older setting')
        self.assertNotIn('AETHER_WALLPAPER_COMMIT', self.stdout.getvalue())

    def test_state_replace_failure_emits_no_receipt(self):
        self.path.mkdir(parents=True)
        with self.assertRaises(OSError):
            self.run_command()
        self.assertTrue(self.path.is_dir())
        self.assertNotIn('AETHER_WALLPAPER_COMMIT', self.stdout.getvalue())

    def test_preview_and_ordinary_cli_do_not_emit_receipts(self):
        output = self.run_command(print=str(self.selection))
        self.assertEqual(json.loads(output), {'preview': True})
        self.assertFalse(self.path.exists())
        self.assertEqual(self.run_command(commit_receipt=False), '')
        self.assertEqual(self.path.read_text(), str(self.selection))


if __name__ == '__main__':
    unittest.main(verbosity=2)
