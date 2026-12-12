// Preserve --base-href and any other Angular build arguments.
const { execFileSync } = require('node:child_process');
execFileSync(process.execPath, [
  require.resolve('@angular/cli/bin/ng.js'), 'build', '--configuration', 'demo', '--stats-json', ...process.argv.slice(2),
], { stdio: 'inherit' });
execFileSync(process.platform === 'win32' ? 'python' : 'python3', ['scripts/web_demo.py'], { stdio: 'inherit' });
