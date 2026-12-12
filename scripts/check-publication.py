"""Check tracked publication inputs without printing file contents or credentials."""
import gzip
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import subprocess


def require(ok, reason):
    if not ok:
        raise SystemExit(reason)


tracked = subprocess.check_output(['git', 'ls-files', '-z']).decode().split('\0')[:-1]
blocked = re.compile(
    r'(^|/)(\.env[^/]*|[^/]+\.(dat|zip|7z|rar|exe|dll|db|sqlite|sav|srm|state|bios|bin|iso|chd|cue|m3u|gba|gbc?|nes|sfc|img|rom|pem|key))$'
    r'|^(testing/UI/results|Imgs/(systems|backgrounds)|docs/images/saves-redesign)/', re.I)
require(not any(blocked.search(p) and p != '.env.example' for p in tracked),
        'Review prohibited publication inputs privately.')
require(all(re.fullmatch(r'SCREENSCRAPER_DEV_(ID|PASSWORD)=\s*', line)
            for line in Path('.env.example').read_text().splitlines()
            if line.strip() and not line.startswith('#')),
        'Environment template must contain empty values only.')

data = Path('reference/rom-reference.sqlite.gz').read_bytes()
require(hashlib.sha256(data).hexdigest() == 'c5c4e412365029fbc322f45517422e1d8cd8d0f86ab8493753e8a94c14d0ba18', 'Review reference snapshot and provider terms.')
db = sqlite3.connect(':memory:')
db.deserialize(gzip.decompress(data))
require(db.execute('PRAGMA integrity_check').fetchone() == ('ok',), 'Invalid reference database.')
require(db.execute('select distinct provider from dataset').fetchall() == [('No-Intro',)],
        'Unexpected bundled provider.')
require(db.execute('select count(*) from release').fetchone() == (47404,), 'Unexpected reference count.')

for filename in ['library', 'scenario']:
    text = Path(f'src/demo/seed/{filename}.json').read_text(encoding='utf8')
    require(not re.search(r'https?://|[a-z]:\\+users\\+|retrogames', text, re.I), 'Review demo seed provenance.')
    for cover in re.findall(r'"boxArt":\s*"([^"]+)"', text):
        require(re.fullmatch(r'assets/covers/[a-z0-9]+\.png', cover) and
                cover.replace('assets/', 'src/demo/') in tracked, 'Invalid demo cover.')
seed = Path('src/demo/seed/library.json')
before = json.loads(seed.read_bytes())
subprocess.run(['node', 'tools/demo-seed/export-demo-seed.mjs', '--check'], check=True)
require(len(before['entries']) == 368, 'Unexpected demo count.')
print('Publication input checks passed. History and hosting require separate private review.')
