"""Check the exact deployment directory independently of the extracted build."""
import io
import json
from pathlib import Path
import sys
import zipfile
from web_demo import BASE, assets, normalized, require, sha, sources, verify_tree

site = Path(sys.argv[1])
rev, files = sources()
expected = assets(files)
expected.update(dict.fromkeys(['index.html', 'main.js', 'styles.css', 'SOURCE.zip',
                               'NOTICES.txt', 'inventory.json', 'version.json', 'REVISION.txt', '.nojekyll']))
verify_tree(site, expected)
require((site / 'REVISION.txt').read_text().strip() == rev and
        json.loads((site / 'version.json').read_bytes()) == {'commit': rev}, 'Wrong demo revision')
require(f'<base href="{BASE}">' in (site / 'index.html').read_text(), 'Wrong public base')
bundle = (site / 'SOURCE.zip').read_bytes()
with zipfile.ZipFile(io.BytesIO(bundle)) as z:
    require(z.comment.decode() == rev and sorted(z.namelist()) == sorted(files), 'Unexpected source members')
    for name, data in files.items():
        require(z.read(name) == data, f'Wrong source content for {name}')
notice = (site / 'NOTICES.txt').read_text(encoding='utf-8')
for name in ['LICENSE', 'docs/WEB_SOURCE.md', 'src/theme-assets/NES.css-MIT.txt',
             'src/theme-assets/Silkscreen-OFL.txt', 'notices/web-tslib.txt']:
    require(files[name].decode() in notice, 'Incomplete notices')
require(rev in notice and sha(bundle) in notice, 'Wrong notice revision or archive digest')
require(set(json.loads((site / 'inventory.json').read_bytes())) ==
        {'@angular/common', '@angular/core', '@angular/platform-browser', 'tslib', 'rxjs'}, 'Check module inventory')

# Reject copies of any private graphic under new names as well as unexpected paths.
for folder in ['Imgs/logos', 'core/minui-defaults/systems']:
    for p in Path(folder).glob('*.png'):
        graphic = p.read_bytes()
        require(all(graphic not in data for data in files.values()), 'Excluded artwork in source')
        require(all(graphic not in f.read_bytes() for f in site.rglob('*') if f.is_file()),
                'Excluded artwork in public files')
print(f'Approved site tree for {rev}, source SHA256 {sha(bundle)}')
