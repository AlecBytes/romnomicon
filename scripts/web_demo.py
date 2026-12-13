"""Build the downloadable web source and check every public output. Python 3.11+."""
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import sys
import zipfile

MANIFEST = Path('scripts/web-files.json')
BUILD = Path('dist/romnomicon-demo')
SITE = BUILD / 'browser'
IMAGE_DIRS = {'src/demo/system-icons': 'assets/system-logos', 'src/demo/covers': 'assets/covers'}
MEDIA = {'Imgs/branding', 'src/theme-assets'}
BASE = '/romnomicon-demo/'
# Shared UI code is published from main without a pinned digest. Artwork, fonts,
# licenses and notices are not: they need a reviewed entry in the manifest.
CODE = ['angular.json', 'package.json', 'package-lock.json', 'tsconfig.json',
        'core/src/minui-layout.json', 'core/src/system-folders.json',
        'scripts/build-demo.cjs', 'scripts/web_demo.py', 'tools/generate-art.py',
        'tools/demo-seed/*.mjs', 'tools/demo-seed/*.py',
        'src/*.ts', 'src/*.html', 'src/*.css', 'src/*.json',
        ':(exclude)src/*.spec.ts', ':(exclude)src/backend/tauri-*.ts']


def require(ok, reason):
    if not ok:
        raise SystemExit(reason)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encode(obj):
    return (json.dumps(obj, indent=2, sort_keys=True) + '\n').encode()


def normalized(path):
    if path.suffix in ('.png', '.ttf'):
        return path.read_bytes()
    return path.read_text(encoding='utf-8').encode()


def web_file(path):
    """Project shared build settings onto the browser target. Never copy desktop settings."""
    data = normalized(path)
    if path.name == 'angular.json':
        config = json.loads(data)
        targets = config['projects']['rom-curator']['architect']
        demo = targets['build']['configurations']['demo']
        require([a['input'] for a in demo['assets']] == ['src/demo/covers', 'src/demo/system-icons', 'src/theme-assets'],
                'Unapproved demo asset inputs')
        targets['build']['options']['assets'] = demo['assets']
        targets['build']['defaultConfiguration'] = 'demo'
        targets.pop('test', None)
        data = encode(config)
    elif path.name == 'package.json':
        package = json.loads(data)
        package['scripts'] = {k: package['scripts'][k] for k in ('start:demo', 'build:demo')}
        data = encode(package)
    return data


def sources():
    standalone = Path('REVISION.txt')
    pinned = json.loads(normalized(MANIFEST))
    code = []
    if standalone.exists() and not Path('.git').exists():
        rev = standalone.read_text().strip()
    else:
        require(not subprocess.check_output(['git', 'status', '--porcelain']),
                'Use a clean checkout for distribution, or start:demo for development.')
        rev = subprocess.check_output(['git', 'rev-parse', 'HEAD']).decode().strip()
        code = subprocess.check_output(['git', 'ls-files', '-z', '--', *CODE]).decode().split('\0')[:-1]
    require(re.fullmatch('[0-9a-f]{40}', rev), 'Invalid revision')
    files = {'REVISION.txt': (rev + '\n').encode()}
    for name in sorted({*pinned, *code}):
        path = Path(name)
        require(path.as_posix() == name and not path.is_absolute() and '..' not in path.parts
                and path.resolve().is_relative_to(Path.cwd()) and not path.is_symlink()
                and not name.startswith(('Imgs/logos/', 'core/minui-defaults/', 'src-tauri/', 'reference/'))
                and not any(part.startswith('.') for part in path.parts)
                and (path.suffix not in ('.exe', '.dat', '.zip', '.gz', '.db', '.env'))
                and (path.suffix != '.png' or path.parent.as_posix() in IMAGE_DIRS)
                and (not name.startswith('core/') or name in ('core/src/system-folders.json', 'core/src/minui-layout.json')),
                'Invalid source selection')
        value = web_file(path)
        require(name not in pinned or sha(value) == pinned[name],
                f'Review changed web input {name} before publication.')
        files[name] = value
    # The published archive has no Git metadata, so its manifest lists every file.
    files[MANIFEST.as_posix()] = encode({k: sha(v) for k, v in files.items() if k != 'REVISION.txt'})
    return rev, files


def archive(rev, files):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, 'w') as bundle:
        bundle.comment = rev.encode()
        for name, data in sorted(files.items()):
            item = zipfile.ZipInfo(name)
            item.create_system = 3
            item.external_attr = 0o100644 << 16
            bundle.writestr(item, data, compress_type=zipfile.ZIP_DEFLATED)
    return buf.getvalue()


def assets(files):
    expected = {}
    for name, value in files.items():
        p = Path(name)
        folder = p.parent.as_posix()
        if folder in IMAGE_DIRS:
            expected[IMAGE_DIRS[folder] + '/' + p.name] = value
        elif folder in MEDIA:
            prefix = 'assets/theme-licenses/' if p.suffix == '.txt' else 'media/'
            expected[prefix + p.name] = value
    require(sum(k.startswith('assets/system-logos/') for k in expected) == 28 and
            sum(k.startswith('assets/covers/') for k in expected) == 12, 'Missing demo artwork')
    return expected


def verify_tree(root, approved):
    actual = set()
    for p in root.rglob('*'):
        require(not p.is_symlink(), 'Unexpected link in output')
        if p.is_file():
            actual.add(p.relative_to(root).as_posix())
    require(actual == set(approved), 'Unexpected or missing static files')
    for name, data in approved.items():
        if data is not None:
            require(normalized(root / name) == data, f'Unapproved output {name}')


def notices(files, rev, bundle):
    # Inspect actual module inputs as well as Angular's license extraction.
    emitted = normalized(BUILD / '3rdpartylicenses.txt').decode()
    packages = set(re.findall(r'^Package: (.+)$', emitted, re.M))
    require(packages == {'@angular/core', '@angular/common', '@angular/platform-browser', 'rxjs'},
            'Review changed Angular license output')
    inputs = json.loads((BUILD / 'stats.json').read_bytes())['inputs']
    modules = set()
    for name in inputs:
        name = name.replace('\\', '/')
        if 'node_modules/' in name:
            parts = name.rsplit('node_modules/', 1)[1].split('/')
            modules.add('/'.join(parts[:2]) if parts[0].startswith('@') else parts[0])
        elif name.startswith(('src/', 'core/', 'Imgs/')):
            require(name in files, 'Unreviewed build input')
    require(modules == packages | {'tslib'}, 'Review changed browser dependencies')
    lock = json.loads(files['package-lock.json'])['packages']
    inventory = {name: {k: lock['node_modules/' + name][k] for k in ('version', 'license', 'integrity')}
                 for name in sorted(packages | modules)}
    terms = [f'ROMnomicon web demo | GPL-3.0-only\nRevision {rev}\nSOURCE.zip SHA256 {sha(bundle)}',
             files['docs/WEB_SOURCE.md'].decode(), files['LICENSE'].decode(),
             files['src/theme-assets/Silkscreen-OFL.txt'].decode(),
             files['src/theme-assets/NES.css-MIT.txt'].decode(), emitted,
             files['notices/web-tslib.txt'].decode()]
    return '\n\n'.join(terms).encode(), encode(inventory)


def assemble():
    rev, files = sources()
    bundle = archive(rev, files)
    approved = assets(files)
    approved.update(dict.fromkeys(['index.html', 'main.js', 'styles.css']))
    verify_tree(SITE, approved)
    for name in ('main.js', 'index.html', 'styles.css'):
        data = normalized(SITE / name)
        require(not re.search(rb'(?i)libretro-thumbnails|[a-z]:[\\/]+(?:users|retrogames)[\\/]+|'
                              rb'SCREENSCRAPER_DEV_|sourceMappingURL=|BEGIN [A-Z ]*PRIVATE KEY', data),
                'Unapproved browser content')
    text, inventory = notices(files, rev, bundle)
    additions = {'NOTICES.txt': text, 'SOURCE.zip': bundle, 'REVISION.txt': files['REVISION.txt'],
                 'inventory.json': inventory, 'version.json': encode({'commit': rev}), '.nojekyll': b''}
    for name, data in additions.items():
        (SITE / name).write_bytes(data)
    verify_tree(SITE, {**approved, **dict.fromkeys(additions)})
    print(f'Web demo {rev}: {len(files)} reviewed sources, {len(approved)+len(additions)} site files')


if __name__ == '__main__':
    if len(sys.argv) == 3 and sys.argv[1] == '--export':
        target = Path(sys.argv[2])
        target.mkdir(parents=True, exist_ok=False)
        revision, source = sources()
        for name, value in source.items():
            p = target / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(value)
    else:
        assemble()
