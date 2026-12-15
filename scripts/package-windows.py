"""Build and verify a private Windows distribution candidate. Does not upload."""
from pathlib import Path
import os
import re
import subprocess
import sys
import zipfile
import io
import tempfile
from distribution import materials, revision, source, verify_artwork
from licenses import TARGET, digest, require
from windows_installer import build_installer

commit = revision()
subprocess.run([sys.executable, 'scripts/check-publication.py'], check=True)
subprocess.run(['cargo', 'deny', '--locked', 'check', 'licenses'], check=True)
bundle, artwork = source(commit)
with tempfile.TemporaryDirectory(prefix='rom-build-') as directory:
    root = Path(directory).resolve()
    with zipfile.ZipFile(io.BytesIO(bundle)) as z:
        z.extractall(root)
    env = os.environ.copy()
    env['CARGO_TARGET_DIR'] = str(root / 'target')
    require(not env.get('RUSTFLAGS') and not env.get('CARGO_ENCODED_RUSTFLAGS'),
            'Run packaging in a clean shell without Rust flags.')
    flags = [f'--remap-path-prefix={root}=/romnomicon',
             f'--remap-path-prefix={Path.home()}=/builder',
             '-Clink-arg=/PDBALTPATH:%_PDB%']
    if 'CARGO_HOME' in env:
        flags.insert(0, f"--remap-path-prefix={env['CARGO_HOME']}=/cargo")
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    for command in (['npm.cmd', 'ci'], [sys.executable, 'scripts/licenses.py'],
                    ['npm.cmd', '--silent', 'run', 'release']):
        subprocess.run(command, cwd=root, env=env, check=True)
    verify_artwork(root, artwork)
    files = materials(root, commit, bundle)
    files['ROMnomicon.exe'] = (root / 'target' / TARGET / 'release/ROMnomicon.exe').read_bytes()
    version, installer = build_installer(root, env, files['ROMnomicon.exe'])
require(revision() == commit, 'Source changed during build.')
for binary in (files['ROMnomicon.exe'], installer):
    require(binary.startswith(b'MZ'), 'Unexpected Windows executable')
    for content in (binary, binary.replace(b'\0', b'')):
        require(not re.search(rb'[a-z]:[\\/]+users[\\/]+', content, re.I)
                and all(str(p).lower().encode() not in content.lower() for p in (root, Path.cwd())),
                'Local path in executable. Keep private and review compiler path remapping.')
Path('target').mkdir(exist_ok=True)
out = Path(tempfile.mkdtemp(prefix=f'candidate-{commit}-', dir=Path('target').absolute()))
stem = f'ROMnomicon-v{version}-Windows-x64'
archive = out / f'{stem}.zip'
with zipfile.ZipFile(archive, 'w', compression=zipfile.ZIP_DEFLATED) as z:
    for name, data in files.items():
        z.writestr(name, data)
with zipfile.ZipFile(archive) as z:
    require(set(z.namelist()) == set(files) and all(z.read(k) == v for k, v in files.items()),
            'Distribution verification failed.')
artifacts = {k: v for k, v in files.items() if k != 'ROMnomicon.exe'}
artifacts[f'{stem}-Setup.exe'] = installer
for name, data in artifacts.items():
    (out / name).write_bytes(data)
artifacts[archive.name] = archive.read_bytes()
sums = ''.join(f'{digest(data)}  {name}\n' for name, data in sorted(artifacts.items()))
(out / 'SHA256SUMS.txt').write_bytes(sums.encode())
for line in (out / 'SHA256SUMS.txt').read_text().splitlines():
    sha, name = line.split('  ')
    require(digest((out / name).read_bytes()) == sha, 'Candidate checksum mismatch.')
print(out, sums, sep='\n')
