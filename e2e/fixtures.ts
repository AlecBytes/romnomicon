import { test as base, expect, type Page } from '@playwright/test';

const APP = 'http://localhost:4310/romnomicon/';
/** The demo's only permitted external host: public libretro box art. */
export const ART_PREFIX = 'https://raw.githubusercontent.com/libretro-thumbnails/';
/** A 1×1 PNG served instead of real box art, so tests never depend on the network. */
const PIXEL = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==', 'base64');

/** What a test page did that it must not: errors, failed requests or unexpected network access. */
export interface Monitor { problems: string[]; artRequests: string[]; }

export async function watch(page: Page): Promise<Monitor> {
  const monitor: Monitor = { problems: [], artRequests: [] };
  await page.route('**/*', route => {
    const url = route.request().url();
    if (url.startsWith(APP) || url.startsWith('data:') || url.startsWith('blob:')) return route.continue();
    if (url.startsWith(ART_PREFIX)) {
      monitor.artRequests.push(url);
      return route.fulfill({ status: 200, contentType: 'image/png', body: PIXEL, headers: { 'access-control-allow-origin': '*' } });
    }
    monitor.problems.push(`Unexpected network request: ${url}`);
    return route.abort();
  });
  page.on('console', message => {
    if (message.type() === 'error') monitor.problems.push(`Console error: ${message.text()}`);
  });
  page.on('pageerror', error => monitor.problems.push(`Page error: ${error.message}`));
  page.on('requestfailed', request => {
    // A reload or Reset demo cancels in-flight requests; that is not a failure.
    if (request.failure()?.errorText === 'net::ERR_ABORTED') return;
    if (!monitor.problems.some(problem => problem.includes(request.url()))) {
      monitor.problems.push(`Request failed: ${request.url()} (${request.failure()?.errorText})`);
    }
  });
  page.on('response', response => {
    if (response.status() >= 400) monitor.problems.push(`HTTP ${response.status()}: ${response.url()}`);
  });
  return monitor;
}

/** Opens the demo and waits for the Library page. */
export async function openDemo(page: Page) {
  await page.goto('./');
  await expect(page.getByRole('button', { name: 'Library', exact: true })).toHaveAttribute('aria-current', 'page');
  await expect(page.getByText('368 ROMs in 12 systems')).toBeVisible();
}

export async function nav(page: Page, name: string) {
  await page.getByRole('navigation', { name: 'Workspace' }).getByRole('button', { name, exact: true }).click();
}

/** Waits until no busy work is shown in the app shell. */
export async function idle(page: Page) {
  await expect(page.locator('.app-shell')).toBeVisible();
  await expect(page.getByRole('navigation', { name: 'Workspace' }).getByRole('button', { name: 'Settings', exact: true })).toBeEnabled();
}

export const test = base.extend<{ monitor: Monitor }>({
  monitor: [async ({ page }, use) => {
    const monitor = await watch(page);
    await use(monitor);
    expect(monitor.problems, 'browser problems during the test').toEqual([]);
  }, { auto: true }],
});

export { expect };
