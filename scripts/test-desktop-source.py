"""Exercise the candidate source and its media checks without publishing."""
import hashlib
import json
import io
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from distribution import DEFAULTS, LOGOS, SYSTEMS, git, reviewed_art, source, verify_artwork
from windows_installer import PLUGINS, verify_members, verify_payload


class DesktopSource(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.commit = git('rev-parse', 'HEAD').decode().strip()
        cls.bundle, cls.art = source(cls.commit)

    def test_archive(self):
        with zipfile.ZipFile(io.BytesIO(self.bundle)) as z:
            self.assertEqual(z.comment.decode(), self.commit)
            self.assertEqual(z.read('REVISION.txt').decode().strip(), self.commit)
            self.assertIsNone(z.testzip())
            self.assertIn('src-tauri/installer.nsh', z.namelist())
            self.assertIn('scripts/windows_installer.py', z.namelist())
            for notice in ('nsis-3.13', 'nsisdl', 'nsis-utils-MIT', 'tauri-installer-MIT'):
                self.assertTrue(z.read(f'notices/{notice}.txt'))
            self.assertEqual(len(set(z.namelist())), len(z.namelist()))
            self.assertEqual(sum(k.startswith('Imgs/branding/') for k in z.namelist()), 5)
            self.assertNotIn('.env', z.namelist())
            self.assertEqual(sum(k.startswith(LOGOS) for k in z.namelist()), 28)
            self.assertEqual(sum(k.startswith(SYSTEMS) for k in z.namelist()), 10)
            originals = {p.read_bytes() for p in Path(LOGOS).glob('*.png')}
            excluded = set(json.loads(z.read('core/src/minui/legacy-art.json')).values())
            for name in z.namelist():
                data = z.read(name)
                self.assertNotIn(data, originals, name)
                self.assertNotIn(hashlib.sha256(data).hexdigest(), excluded, name)
            for name, data in self.art.items():
                self.assertEqual(z.read(name), data)
            files = {name: z.read(name) for name in z.namelist()
                     if not name.startswith(LOGOS)}
            for name in ('src/demo/system-icons/gb.png', 'src/extra.png', DEFAULTS + 'extra.txt', SYSTEMS + 'NES.png',
                         DEFAULTS + 'menu/Collections.png', DEFAULTS + 'logos/personal.png'):
                with self.assertRaises(SystemExit):
                    reviewed_art({**files, name: b'unreviewed'})

    def test_build_inputs_and_output(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with zipfile.ZipFile(io.BytesIO(self.bundle)) as z:
                z.extractall(root)
            logos = root / 'dist/rom-curator/browser/assets/system-logos'
            shutil.copytree(root / LOGOS, logos)
            verify_artwork(root, self.art)
            for path in (root / DEFAULTS / 'unexpected.txt', logos / 'extra.png'):
                path.write_bytes(b'unreviewed')
                with self.assertRaises(SystemExit):
                    verify_artwork(root, self.art)
                path.unlink()


class InstallerPayload(unittest.TestCase):
    def test_reject_unknown_and_duplicate_members_before_extraction(self):
        names = ['ROMnomicon.exe', 'uninstall.exe', *('$PLUGINSDIR/' + name for name in PLUGINS)]
        for extra in ('personal.png', 'ROMnomicon.exe', '../outside'):
            listing = ''.join(f'Path = {name}\n' for name in names + [extra])
            with patch('subprocess.check_output', return_value=listing), self.assertRaises(SystemExit):
                verify_payload('setup.exe', b'app', None)

    def test_reject_changed_app_or_plugin(self):
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory) / 'payload'

            def extract(*args, **kwargs):
                (out / '$PLUGINSDIR').mkdir()
                (out / '$PLUGINSDIR/test.dll').write_bytes(b'plugin')
                (out / 'ROMnomicon.exe').write_bytes(b'app')

            listing = 'Path = ROMnomicon.exe\nPath = $PLUGINSDIR/test.dll\n'
            expected = {'$PLUGINSDIR/test.dll': hashlib.sha256(b'plugin').hexdigest(),
                        'ROMnomicon.exe': hashlib.sha256(b'app').hexdigest()}
            with patch('subprocess.run', extract), patch('subprocess.check_output', return_value=listing):
                verify_members('setup.exe', out, expected)
                out = Path(directory) / 'changed-app'
                with self.assertRaises(SystemExit):
                    verify_members('setup.exe', out, {**expected, 'ROMnomicon.exe': 'different'})
                out = Path(directory) / 'changed-plugin'
                expected['$PLUGINSDIR/test.dll'] = 'different'
                with self.assertRaises(SystemExit):
                    verify_members('setup.exe', out, expected)


if __name__ == '__main__':
    unittest.main()
