"""Build and verify a private Windows distribution candidate. Does not upload."""
from pathlib import Path
import os
import re
import subprocess
import sys
import zipfile
from distribution import materials, revision
from licenses import TARGET, digest, require

# Rust panic locations and the MSVC CodeView record can expose absolute paths.
# Apply flags only to this build. No machine-wide Cargo configuration changes.
flags = [f'--remap-path-prefix={Path.cwd()}=/romnomicon',
         f'--remap-path-prefix={Path.home()}=/builder',
         '-Clink-arg=/PDBALTPATH:%_PDB%']
if 'CARGO_HOME' in os.environ:
    flags.insert(0, f"--remap-path-prefix={os.environ['CARGO_HOME']}=/cargo")
require(not os.getenv('RUSTFLAGS') and not os.getenv('CARGO_ENCODED_RUSTFLAGS'),
        'Run packaging in a clean shell without Rust flags.')
os.environ['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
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
binary = files['ROMnomicon.exe']
for content in (binary, binary.replace(b'\0', b'')):
    require(not re.search(rb'[a-z]:[\\/]+users[\\/]+', content, re.I)
            and str(Path.cwd()).lower().encode() not in content.lower(),
            'Local path in executable. Keep private and review compiler path remapping.')
archive = Path('target') / f'ROMnomicon-{commit}-private.zip'
with zipfile.ZipFile(archive, 'w', compression=zipfile.ZIP_DEFLATED) as z:
    for name, data in files.items():
        z.writestr(name, data)
with zipfile.ZipFile(archive) as z:
    require(set(z.namelist()) == set(files) and all(z.read(k) == v for k, v in files.items()),
            'Distribution verification failed.')
print(archive, digest(archive.read_bytes()))
