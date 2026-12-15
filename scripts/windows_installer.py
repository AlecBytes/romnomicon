"""Verify the installer produced by the locked Windows Tauri CLI."""
import json
import re
import subprocess

from licenses import TARGET, digest, require


# Tauri CLI 2.12.6, NSIS 3.13 Unicode, nsis-tauri-utils 0.5.3.
PLUGINS = {
    'modern-wizard.bmp': '3ad2dc318056d0a2024af1804ea741146cfc18cc404649a44610cbf8b2056cf2',
    'nsDialogs.dll': '9c76f4d53ceee2a471c936e0899688405e1009ce962d140e9acb49ed68d114cb',
    'NSISdl.dll': 'd3e61c4df837625ac0503cea5b6765a04d37fc35399899a5503b53a3108bfbf6',
    'nsis_tauri_utils.dll': '5ba143b5db4a87d32d6e7802e033330aae56cbceabe0d1e3ba41948385ad4709',
    'StartMenu.dll': '39870682e7d1c026cd2b33ca25591db28250dde17de7eb1feec404222d534ffc',
    'System.dll': 'afe032f942e2ed0bf7494ec08ba813f5739fb522c640bde81d30ecaf9f894432',
}


def verify_payload(setup, binary, output):
    expected = {'$PLUGINSDIR/' + name: sha for name, sha in PLUGINS.items()}
    expected['ROMnomicon.exe'] = digest(binary)
    # 7-Zip 26.06 exposes the generated NSIS uninstaller. Its stub varies
    # with the release, so verify its nested payload separately.
    verify_members(setup, output, expected, nested='uninstall.exe')
    verify_members(output / 'uninstall.exe', output / 'unpacked', {
        '$PLUGINSDIR/System.dll': PLUGINS['System.dll'],
        '$PLUGINSDIR/nsis_tauri_utils.dll': PLUGINS['nsis_tauri_utils.dll'],
        '$PLUGINSDIR/LangDLL.dll': '3c8b2629048c118e4fcf80188cbcdaad3a668270e49fd95d2809feccc98fe220',
    })


def verify_members(setup, output, expected, nested=None):
    listing = subprocess.check_output(['7z.exe', 'l', '-tNSIS', '-slt', '-ba', setup], text=True)
    names = [line[7:].replace('\\', '/') for line in listing.splitlines() if line.startswith('Path = ')]
    allowed = list(expected) + ([nested] if nested else [])
    require(sorted(names) == sorted(allowed), 'Unexpected NSIS members. Check 7-Zip (26.06) and payload.')
    output.mkdir()
    subprocess.run(['7z.exe', 'x', '-tNSIS', '-y', f'-o{output}', setup], check=True)
    actual = {p.relative_to(output).as_posix(): digest(p.read_bytes())
              for p in output.rglob('*') if p.is_file()}
    if nested:
        require(actual.pop(nested, None), 'Missing generated uninstaller.')
    require(actual == expected, 'Installer support files or application differ from reviewed inputs.')


def build_installer(root, env, binary):
    version = json.loads((root / 'src-tauri/tauri.conf.json').read_bytes())['version']
    require(re.fullmatch(r'\d+\.\d+\.\d+', version), 'Expected a Windows release version.')
    release = root / 'target' / TARGET / 'release'
    # Bundle the already verified executable without rewriting its updater marker.
    subprocess.run(['npm.cmd', 'run', 'tauri', '--', 'bundle', '--ci', '--target', TARGET,
                    '--bundles', 'nsis', '--no-binary-patching'], cwd=root, env=env, check=True)
    script = (release / 'nsis/x64/installer.nsi').read_text(encoding='utf-8-sig')
    for directive in ('!define INSTALLMODE "currentUser"', '!define BUNDLEID "local.romcurator.desktop"',
                      '!define INSTALLWEBVIEW2MODE "downloadBootstrapper"',
                      '!define WEBVIEW2INSTALLERARGS "/silent"', '!insertmacro NSIS_HOOK_PREINSTALL',
                      f'!include "{root / "src-tauri/installer.nsh"}"'):
        require(directive in map(str.strip, script.splitlines()),
                'Unexpected NSIS setup policy: ' + directive)
    setup = release / 'bundle/nsis' / f'ROMnomicon_{version}_x64-setup.exe'
    verify_payload(setup, binary, root / 'extracted')
    return version, setup.read_bytes()
