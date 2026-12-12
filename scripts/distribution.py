"""Assemble local distribution material. No network or publishing."""
from pathlib import Path
import io
import json
import re
import sys
import subprocess
import zipfile

from licenses import BASE, digest, read, require

ROOT_FILES = [
    'LICENSE', 'THIRD_PARTY_NOTICES.md', 'package.json', 'package-lock.json',
    'angular.json', 'tsconfig.json', 'tsconfig.spec.json', 'Cargo.lock', 'Cargo.toml',
    'deny.toml', 'playwright.config.ts', '.gitattributes', '.gitignore', '.env.example',
    'docs/DEVELOPMENT.md', 'docs/DISTRIBUTION.md', 'docs/REFERENCE_DATA.md',
]
SOURCE_DIRS = ['src', 'src-tauri', 'core', 'reference', 'tools', 'scripts', 'Imgs/logos', 'notices', 'e2e']
ASSETS = ['LICENSE', 'THIRD_PARTY_NOTICES.md', 'reference/NOTICE.md', 'Imgs/logos/LICENSE.txt',
          'src/theme-assets/NES.css-MIT.txt', 'src/theme-assets/Silkscreen-OFL.txt']
ALLOWED = {'.ts', '.js', '.rs', '.html', '.css', '.toml', '.lock', '.json', '.mjs',
           '.cjs', '.py', '.sql', '.md', '.svg', '.png', '.ttf', '.ico', '.txt'}


def git(*args):
    return subprocess.check_output(['git', *args])


def revision():
    require(not git('status', '--porcelain', '--untracked-files=normal'),
            'Distribution requires a clean checkout. Use start:demo for development.')
    return git('rev-parse', 'HEAD').decode().strip()


def source(commit):
    data = git('archive', '--format=zip', commit, '--', *ROOT_FILES, *SOURCE_DIRS)
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = set(z.namelist())
        require(z.comment.decode() == commit and not z.testzip(), 'Invalid source revision')
        require(set(ROOT_FILES + ['src/main.ts', 'core/src/lib.rs', 'src-tauri/src/main.rs',
                                  'reference/rom-reference.sqlite.gz']) <= names, 'Missing source files')
        for name in names:
            if name.endswith('/') or name in ROOT_FILES or name == 'reference/rom-reference.sqlite.gz':
                continue
            require(Path(name).suffix.lower() in ALLOWED and '/.env' not in name,
                    'Unexpected source archive input. Review privately.')
    return data


def materials(build, commit):
    angular = read(build / '3rdpartylicenses.txt')
    packages = set(re.findall(r'^Package: (.+)$', angular, re.M))
    expected = {'@angular/core', '@angular/common', '@angular/platform-browser', 'rxjs'}
    if build.name == 'rom-curator':
        expected.update(['@tauri-apps/api', '@tauri-apps/plugin-dialog'])
    require(packages == expected, 'Review the emitted Angular package list.')
    inventory = json.loads(read(BASE / 'inventory.json'))
    for lock, value in inventory['locks'].items():
        require(digest(read(Path(lock)).encode()) == value, 'Review changed dependencies.')
    bundle = source(commit)
    sections = [f'ROMnomicon GPL-3.0-only\nRevision {commit}\nSOURCE.zip SHA256 {digest(bundle)}',
                *(read(Path(f)) for f in ASSETS), angular, read(BASE / 'dependencies.txt')]
    return {'NOTICES.txt': '\n\n'.join(sections).encode(), 'SOURCE.zip': bundle,
            'inventory.json': (BASE / 'inventory.json').read_bytes(),
            'REVISION.txt': (commit + '\n').encode()}


if __name__ == '__main__':
    build = Path('dist/romnomicon-demo')
    subprocess.run([sys.executable,
                    'scripts/check-publication.py'], check=True)
    for name, value in materials(build, revision()).items():
        (build / 'browser' / name).write_bytes(value)
