"""Exercise the candidate source and its media checks without publishing."""
import io
from pathlib import Path
import shutil
import tempfile
import unittest
import zipfile

from distribution import DEFAULTS, LOGOS, SYSTEMS, git, reviewed_art, source, verify_artwork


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
            self.assertEqual(len(set(z.namelist())), len(z.namelist()))
            self.assertEqual(sum(k.startswith('Imgs/branding/') for k in z.namelist()), 5)
            self.assertNotIn('.env', z.namelist())
            self.assertEqual(sum(k.startswith(LOGOS) for k in z.namelist()), 28)
            self.assertEqual(sum(k.startswith(SYSTEMS) for k in z.namelist()), 10)
            originals = {p.read_bytes() for folder in (LOGOS, SYSTEMS)
                         for p in Path(folder).glob('*.png')}
            for name in z.namelist():
                self.assertNotIn(z.read(name), originals, name)
            for name, data in self.art.items():
                self.assertEqual(z.read(name), data)
            files = {name: z.read(name) for name in z.namelist()
                     if not name.startswith((LOGOS, SYSTEMS))}
            for name in ('src/demo/system-icons/gb.png', 'src/extra.png', DEFAULTS + 'extra.txt'):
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


if __name__ == '__main__':
    unittest.main()
