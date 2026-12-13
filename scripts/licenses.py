"""Reproduce the Windows inventory. Never update the baseline in CI."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

TARGET = 'x86_64-pc-windows-msvc'
BASE = Path('notices')
LICENSES = re.compile('licen[cs]e|copying|copyright|notice|unlicense', re.I)


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def digest(content):
    return hashlib.sha256(content).hexdigest()


def read(file):
    return file.read_text(encoding='utf-8-sig').strip()


def classify(graph):
    """Follow the selected desktop root, separating build scripts and proc macros."""
    nodes = {n['id']: n for n in graph['resolve']['nodes']}
    packages = {p['id']: p for p in graph['packages']}
    root = next(k for k, p in packages.items() if p['name'] == 'rom-curator')
    pending = [(root, 'runtime')]
    seen = set()
    while pending:
        key, role = pending.pop()
        if (key, role) in seen:
            continue
        seen.add((key, role))
        for edge in nodes[key]['deps']:
            target = packages[edge['pkg']]
            macro = any('proc-macro' in t['kind'] for t in target['targets'])
            for kind in edge['dep_kinds']:
                if kind['kind'] != 'dev':
                    child = 'build' if macro or kind['kind'] == 'build' else role
                    pending.append((edge['pkg'], child))
    for key, p in packages.items():
        if p['source']:
            roles = [r for r in ('runtime', 'build') if (key, r) in seen]
            yield p, roles or ['workspace/test'], sorted(nodes[key]['features'])


def inventory():
    graph = json.loads(subprocess.check_output([
        'cargo', 'metadata', '--locked', '--filter-platform', TARGET,
        '--features', 'rom-curator/custom-protocol', '--format-version', '1']))
    rows, texts = {}, {}
    mpl = next(Path(p['manifest_path']).parent / 'LICENSE' for p in graph['packages']
               if p['name'] == 'cssparser')
    require('Mozilla Public License Version 2.0' in read(mpl), 'Verify MPL text')

    def add(key, license_id, root, roles, features):
        require(license_id, f'Missing license for {key}')
        docs = {}
        for item in sorted(root.iterdir()):
            if not LICENSES.match(item.name):
                continue
            for path in sorted(item.rglob('*')) if item.is_dir() else [item]:
                if path.is_file():
                    docs[path.relative_to(root).as_posix()] = read(path)
        supplement = BASE / 'upstream' / (key.split(':')[-1] + '.txt')
        if not docs and supplement.exists():
            docs['upstream'] = read(supplement)
        if key.startswith('cargo:selectors-'):
            docs['MPL-2.0 standard terms'] = read(mpl)
        if key.startswith('npm:@tauri-apps/plugin-dialog-'):
            docs['Tauri MIT terms'] = read(Path('node_modules/@tauri-apps/api/LICENSE-MIT'))
        require(docs and sum(map(len, docs.values())) > 300, f'Collect notices for {key}')
        pointers = {}
        for name, content in docs.items():
            sha = digest(content.encode())
            texts.setdefault(sha, [content, []])[1].append(f'{key} / {name}')
            pointers[name] = sha
        rows[key] = dict(license=license_id, roles=roles, features=features, notices=pointers)

    for p, roles, features in classify(graph):
        add('cargo:' + p['name'] + '-' + p['version'], p['license'],
            Path(p['manifest_path']).parent, roles, features)
    # The Rust bindings and the bundled Microsoft loader have separate terms.
    roots = {p['name']: Path(p['manifest_path']).parent for p in graph['packages']
             if p['name'] in {'webview2-com-sys', 'libsqlite3-sys'}}
    loader = roots['webview2-com-sys'] / 'x64/WebView2LoaderStatic.lib'
    require(digest(loader.read_bytes()) == '89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8',
            'Review the changed WebView2 SDK loader and Microsoft notices.')
    add('native:WebView2LoaderStatic-1.0.3800.47', 'BSD-3-Clause',
        BASE / 'native/WebView2-1.0.3800.47', ['runtime'], ['x64'])
    sqlite = roots['libsqlite3-sys'] / 'sqlite3/sqlite3.c'
    require(digest(sqlite.read_bytes()) == 'c01235302fe80da901fb70c7622c39147e29d9f29b7f6eb746b23517f320c90d',
            'Review the changed SQLite amalgamation and its provenance.')
    for path, p in json.loads(read(Path('package-lock.json')))['packages'].items():
        if not path or p.get('dev'):
            continue
        name = path.split('node_modules/')[-1]
        installed = json.loads(read(Path(path) / 'package.json'))
        require(installed['version'] == p['version'] and installed['name'] == name, 'Run npm ci')
        require(p.get('license') in {'0BSD', 'MIT', 'BSD-2-Clause', 'Apache-2.0',
                'Apache-2.0 OR MIT', 'MIT OR Apache-2.0'}, f'Review npm license for {name}')
        add('npm:' + name + '-' + p['version'], p['license'], Path(path), ['production candidate'], [])
    locks = {name: digest(read(Path(name)).encode()) for name in ('Cargo.lock', 'package-lock.json')}
    data = dict(target=TARGET, locks=locks, components=rows)
    body = []
    for sha, (content, owners) in sorted(texts.items()):
        body.append('\n'.join(sorted(owners)) + '\nSHA256 ' + sha + '\n\n' + content)
    return json.dumps(data, indent=2, sort_keys=True), '\n\n'.join(body)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--propose', action='store_true', help='Generate candidates for manual review in target/')
    args = parser.parse_args()
    for name, value in zip(('inventory.json', 'dependencies.txt'), inventory()):
        if args.propose:
            Path('target').mkdir(exist_ok=True)
            (Path('target') / name).write_bytes((value + '\n').encode())
        else:
            require(read(BASE / name) == value, f'Unreviewed dependency, feature or notice change in {name}')
    print('Proposed inventory in target/' if args.propose else 'Locked license inventory matches.')
