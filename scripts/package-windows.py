"""Build and verify a private Windows distribution candidate. Does not upload."""
from pathlib import Path
import subprocess
import sys
import zipfile
from distribution import materials, revision
from licenses import TARGET, digest, require

commit = revision()
for command in ([sys.executable, 'scripts/check-publication.py'],
                ['cargo', 'deny', '--locked', 'check', 'licenses'],
                [sys.executable, 'scripts/licenses.py'],
                ['npm.cmd', '--silent', 'run', 'release']):
    subprocess.run(command, check=True)
require(revision() == commit, 'Source changed during build.')
files = materials(Path('dist/rom-curator'), commit)
files['ROMnomicon.exe'] = (Path('target') / TARGET / 'release/ROMnomicon.exe').read_bytes()
require(files['ROMnomicon.exe'].startswith(b'MZ'), 'Unexpected Windows executable')
archive = Path('target') / f'ROMnomicon-{commit}-private.zip'
with zipfile.ZipFile(archive, 'w', compression=zipfile.ZIP_DEFLATED) as z:
    for name, data in files.items():
        z.writestr(name, data)
with zipfile.ZipFile(archive) as z:
    require(set(z.namelist()) == set(files) and all(z.read(k) == v for k, v in files.items()),
            'Distribution verification failed.')
print(archive, digest(archive.read_bytes()))
