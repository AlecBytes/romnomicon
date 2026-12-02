import { defineConfig, devices } from '@playwright/test';

/**
 * Browser regression tests for the static web demo. They run against the real
 * `npm run build:demo` output served under /romnomicon/ (build it first; the
 * `test:e2e` script does). Physical card and desktop behavior is out of scope.
 */
export default defineConfig({
  testDir: 'e2e',
  fullyParallel: true,
  forbidOnly: !!process.env['CI'],
  retries: process.env['CI'] ? 1 : 0,
  reporter: process.env['CI'] ? [['list'], ['html', { open: 'never' }]] : 'list',
  timeout: 60_000,
  expect: { timeout: 15_000 },
  use: {
    baseURL: 'http://localhost:4310/romnomicon/',
    trace: 'retain-on-failure',
    viewport: { width: 1400, height: 900 },
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 1400, height: 900 } } }],
  webServer: {
    command: 'node scripts/serve-demo.mjs dist/romnomicon-demo/browser 4310',
    url: 'http://localhost:4310/romnomicon/',
    reuseExistingServer: !process.env['CI'],
    timeout: 30_000,
  },
});
