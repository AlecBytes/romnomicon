const { spawnSync } = require('node:child_process');
const { closeSync, existsSync, mkdirSync, openSync, readFileSync, statSync } = require('node:fs');
const path = require('node:path');

const project = path.resolve(__dirname, '..');
const target = path.join(project, 'target');
const triple = 'x86_64-pc-windows-msvc';
const executable = path.join(target, triple, 'release', 'ROMnomicon.exe');
const logPath = path.join(target, `release-build-${Date.now()}-${process.pid}.log`);

try {
  const previous = statSync(executable, { throwIfNoEntry: false });
  mkdirSync(target, { recursive: true });
  const log = openSync(logPath, 'wx');
  let result;

  try {
    const tauri = require.resolve('@tauri-apps/cli/tauri.js');
    result = spawnSync(process.execPath, [
      tauri, 'build', '--no-bundle', '--target', triple, '--features', 'custom-protocol', '--', '--locked',
    ], {
      cwd: project,
      env: { ...process.env, CARGO_TARGET_DIR: target },
      stdio: ['ignore', log, log],
    });
  } finally {
    closeSync(log);
  }

  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`Tauri exited with ${result.signal ?? result.status}`);
  }

  const current = statSync(executable, { throwIfNoEntry: false });
  if (!current?.isFile() || current.size === 0) {
    throw new Error(`Expected a Windows executable at ${executable}`);
  }

  const reused = previous?.mtimeMs === current.mtimeMs && previous.size === current.size;
  console.log(`${reused ? 'Already current' : 'Rebuilt'}: ${executable}`);
} catch (error) {
  console.error(`Release failed: ${error.message}`);
  if (existsSync(logPath)) {
    console.error(`Full log: ${logPath}`);
    const tail = readFileSync(logPath, 'utf8').trimEnd().split(/\r?\n/).slice(-12).join('\n');
    if (tail) console.error(tail.slice(-4000));
  }
  process.exitCode = 1;
}
