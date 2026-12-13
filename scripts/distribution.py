"""Prepare a Windows candidate from reviewed desktop inputs. Public demo builds use web_demo.py."""
from pathlib import Path
import io
import json
import re
import subprocess
import zipfile

from licenses import BASE, digest, read, require

ROOT_FILES = [
    'LICENSE', 'THIRD_PARTY_NOTICES.md', 'package.json', 'package-lock.json',
    'angular.json', 'tsconfig.json', 'tsconfig.spec.json', 'Cargo.lock', 'Cargo.toml',
    'deny.toml', 'playwright.config.ts', '.gitattributes', '.gitignore', '.env.example',
    'docs/DESKTOP_ARTWORK.md', 'docs/DEVELOPMENT.md', 'docs/DISTRIBUTION.md', 'docs/REFERENCE_DATA.md',
]
SOURCE_DIRS = ['src', 'src-tauri', 'core', 'reference', 'tools', 'scripts', 'Imgs/branding', 'notices', 'e2e']
ASSETS = ['LICENSE', 'THIRD_PARTY_NOTICES.md', 'reference/NOTICE.md',
          'src/theme-assets/NES.css-MIT.txt', 'src/theme-assets/Silkscreen-OFL.txt']
ALLOWED = {'.ts', '.js', '.rs', '.html', '.css', '.toml', '.lock', '.json', '.mjs',
           '.cjs', '.py', '.sql', '.md', '.svg', '.png', '.ttf', '.ico', '.txt'}


def git(*args):
    return subprocess.check_output(['git', *args])


def revision():
    require(not git('status', '--porcelain', '--untracked-files=normal'),
            'Distribution requires a clean checkout. Use start:demo for development.')
    return git('rev-parse', 'HEAD').decode().strip()


SYSTEM_ICONS = {
    'Game Boy': 'gb', 'Game Boy Advance': 'gba', 'Game Boy Color': 'gbc',
    'NES': 'nes', 'SNES': 'snes', 'Sega 32X': 'sega32x', 'Sega CD': 'segacd',
    'Sega Game Gear': 'gg', 'Sega Genesis': 'megadrive', 'Sony Playstation 1': 'psx',
}
LOGOS = 'Imgs/logos/'
DEFAULTS = 'core/minui-defaults/'
SYSTEMS = DEFAULTS + 'systems/'


def reviewed_art(files):
    """Validate every media input before rendering the two desktop packs."""
    from PIL import Image

    web = json.loads(files['scripts/web-files.json'])
    media = {'.png', '.svg', '.ico', '.ttf'}
    approved = {name: sha for name, sha in web.items() if Path(name).suffix in media}
    approved.update(json.loads(files['scripts/desktop-assets.json']))
    actual = {name: digest(data) for name, data in files.items()
              if Path(name).suffix.lower() in media or name.startswith(DEFAULTS)}
    require(actual == approved, 'Unexpected desktop media or MinUI defaults. Review before packaging.')
    icons = {Path(name).name: files[name] for name in approved if name.startswith('src/demo/system-icons/')}
    require(len(icons) == 28, 'Review system icon coverage.')
    artwork = {LOGOS + name: data for name, data in icons.items()}
    for system, key in SYSTEM_ICONS.items():
        with Image.open(io.BytesIO(icons[key + '.png'])) as icon:
            # Integer scaling preserves the pixel artwork on MinUI screens.
            out = io.BytesIO()
            icon.convert('RGBA').resize((312, 192), Image.Resampling.NEAREST).save(out, 'PNG')
            artwork[SYSTEMS + system + '.png'] = out.getvalue()
    return artwork


def source(commit):
    # Neither the Angular glob nor the Rust recursive embed sees the checkout.
    data = git('-c', 'core.autocrlf=false', 'archive', '--format=zip', commit, '--',
               *ROOT_FILES, *SOURCE_DIRS, ':(exclude)core/minui-defaults/systems',
               ':(exclude)core/minui-defaults/README.md')
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        require(z.comment.decode() == commit and not z.testzip(), 'Invalid source revision')
        files = {}
        for item in z.infolist():
            if item.is_dir():
                continue
            name = item.filename
            require(not name.startswith((LOGOS, SYSTEMS)) and
                    (name in ROOT_FILES or name == 'reference/rom-reference.sqlite.gz' or
                     (Path(name).suffix.lower() in ALLOWED and '/.env' not in name)),
                    'Unexpected source archive input. Review privately.')
            files[name] = z.read(item)
    require(set(ROOT_FILES + ['src/main.ts', 'core/src/lib.rs', 'src-tauri/src/main.rs',
                              'reference/rom-reference.sqlite.gz']) <= files.keys(), 'Missing source files')
    artwork = reviewed_art(files)
    files.update(artwork)
    files['REVISION.txt'] = (commit + '\n').encode()
    result = io.BytesIO()
    with zipfile.ZipFile(result, 'w') as out:
        out.comment = commit.encode()
        for name, data in sorted(files.items()):
            out.writestr(zipfile.ZipInfo(name), data, compress_type=zipfile.ZIP_DEFLATED)
    return result.getvalue(), artwork


def verify_artwork(root, artwork):
    for folder, prefix in [(root / LOGOS, LOGOS), (root / SYSTEMS, SYSTEMS),
                           (root / 'dist/rom-curator/browser/assets/system-logos', LOGOS)]:
        actual = {prefix + p.relative_to(folder).as_posix(): p.read_bytes()
                  for p in folder.rglob('*') if p.is_file()}
        require(actual == {k: v for k, v in artwork.items() if k.startswith(prefix)},
                'Unexpected staged or emitted desktop artwork.')


def materials(build, commit, bundle):
    angular = read(build / '3rdpartylicenses.txt')
    packages = set(re.findall(r'^Package: (.+)$', angular, re.M))
    expected = {'@angular/core', '@angular/common', '@angular/platform-browser', 'rxjs'}
    expected.update(['@tauri-apps/api', '@tauri-apps/plugin-dialog'])
    require(packages == expected, 'Review the emitted Angular package list.')
    inventory = json.loads(read(BASE / 'inventory.json'))
    for lock, value in inventory['locks'].items():
        require(digest(read(Path(lock)).encode()) == value, 'Review changed dependencies.')
    sections = [f'ROMnomicon GPL-3.0-only\nRevision {commit}\nSOURCE.zip SHA256 {digest(bundle)}',
                *(read(Path(f)) for f in ASSETS), angular, read(BASE / 'dependencies.txt')]
    return {'NOTICES.txt': '\n\n'.join(sections).encode(), 'SOURCE.zip': bundle,
            'inventory.json': (BASE / 'inventory.json').read_bytes(),
            'REVISION.txt': (commit + '\n').encode()}
