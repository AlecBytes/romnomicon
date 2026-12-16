import type { Page } from '@playwright/test';
import { expect, idle, nav, openDemo, test, watch } from './fixtures';

/** Selects the list source and the Miyoo (F:) card destination, then compares. */
async function compareListWithMiyoo(page: Page) {
  await nav(page, 'Compare');
  const setup = page.getByRole('region', { name: 'Comparison setup' });
  await setup.getByLabel('Source type').selectOption('list');
  await setup.locator('#list').selectOption({ label: 'Pocket Classics · 26 ROMs' });
  await setup.getByLabel('Destination type').selectOption('card');
  await setup.getByLabel('Destination SD card').selectOption('F:\\');
  await expect(setup.getByText('F:\\Roms')).toBeVisible();
  await setup.getByRole('button', { name: /^Compare( again)?$/ }).click();
  await expect(page.locator('#comparison-title')).toBeVisible();
  await expect(page.getByRole('button', { name: /^Upload ROMs \(\d+\)$/ })).toBeVisible();
  await idle(page);
  await openResults(page);
}

/** Expands the ROM results so the comparison counts are shown. */
async function openResults(page: Page) {
  const toggle = page.locator('button.result-toggle').first();
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
  await expect(page.locator('[aria-label="Comparison counts"]')).toBeVisible();
}

const count = (page: Page, label: string) =>
  page.locator('[aria-label="Comparison counts"] > div', { hasText: label }).locator('b');

/** The Miyoo card's last upload time as SD Cards shows it. */
async function miyooLastUpload(page: Page) {
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Miyoo Mini Plus - Main/ }).click();
  await expect(page.locator('.card-storage-figures')).toBeVisible();
  const lastUpload = page.locator('dt', { hasText: 'Last upload' }).locator('xpath=following-sibling::dd');
  return (await lastUpload.textContent())?.trim() ?? '';
}

test('opens on Library under /romnomicon/ with the banner, logos and box art', async ({ page, monitor }) => {
  await openDemo(page);
  expect(new URL(page.url()).pathname).toBe('/romnomicon/');
  const banner = page.getByRole('complementary', { name: 'Demo notice' });
  await expect(banner).toContainText('Live demo \u00b7 Beta');
  await expect(page.locator('.brand .badge')).toHaveText(/^v\d+\.\d+\.\d+ Beta$/);
  await expect(banner).toContainText('ROMnomicon is an independent ROM library and SD card management application.');
  await expect(banner).toContainText('This interactive demo uses simulated library data and does not distribute ROMs or BIOS files.');
  await expect(banner).toContainText('ROMnomicon is not affiliated with or endorsed by any game publisher or console manufacturer.');
  await expect(banner.getByRole('button', { name: 'Reset demo' })).toBeVisible();
  await expect(page.getByText('E:\\ROMnomicon Library')).toBeVisible();

  for (const [name, file] of [['Licenses', 'NOTICES.txt'], ['Source', 'SOURCE.zip']]) {
    await expect(banner.getByRole('link', { name })).toHaveAttribute('href', file);
    const response = await page.request.get(new URL(file, page.url()).href);
    expect(response.ok()).toBe(true);
    if (name === 'Source') expect((await response.body()).subarray(0, 2).toString()).toBe('PK');
    else expect(await response.text()).toContain('GNU GENERAL PUBLIC LICENSE');
  }
  const logo = page.locator('img[src^="assets/system-logos/"]').first();
  await expect(logo).toBeVisible();
  await expect.poll(() => logo.evaluate((image: HTMLImageElement) => image.naturalWidth)).toBe(104);
  await expect(page.locator('rom-thumbnail img[src^="blob:"]').first()).toBeVisible();
  expect(monitor.artRequests.length).toBeGreaterThan(0);
  const fontsLoaded = await page.evaluate(async () => { await document.fonts.ready; return [...document.fonts].some(font => font.status === 'loaded'); });
  expect(fontsLoaded).toBe(true);
});

test('keeps the demo disclaimer readable on a mobile viewport', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openDemo(page);
  const banner = page.getByRole('complementary', { name: 'Demo notice' });
  await expect(banner).toContainText('ROMnomicon is an independent ROM library');
  await expect(banner.getByRole('button', { name: 'Reset demo' })).toBeVisible();
  const box = await banner.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.x).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width).toBeLessThanOrEqual(390);
  await expect(page.getByRole('navigation', { name: 'Workspace' })).toBeVisible();
});

test('filters ROMs within a system', async ({ page }) => {
  await openDemo(page);
  await page.getByRole('complementary', { name: 'Systems' }).getByRole('button', { name: /^Game Boy Advance/ }).click();
  await expect(page.getByRole('heading', { name: 'Game Boy Advance', level: 2 })).toBeVisible();
  await page.getByRole('searchbox', { name: 'Search this system' }).fill('Cloudforge');
  const rows = page.locator('table.library-table tbody tr');
  await expect(rows).toHaveCount(3);
  await rows.first().click();
  await expect(page.getByRole('complementary', { name: 'ROM details' })).toContainText('Cloudforge');
});

test('creates and renames a ROM list that Compare can use', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'ROM Lists');
  await page.getByRole('button', { name: 'New list' }).click();
  await page.locator('#name').fill('Test picks');
  await page.getByRole('button', { name: /^Select all \d+ ROMs for / }).first().click();
  await page.getByRole('button', { name: 'Save list' }).click();
  await expect(page.locator('#edit-list option', { hasText: 'Test picks' })).toHaveCount(1);

  await page.locator('#name').fill('Test picks renamed');
  await page.getByRole('button', { name: 'Save list' }).click();
  await expect(page.locator('#edit-list option', { hasText: 'Test picks renamed' })).toHaveCount(1);
  await nav(page, 'Compare');
  await expect(page.locator('#list option', { hasText: 'Test picks renamed' })).toHaveCount(1);
});

test('registers an unregistered card after an explicit firmware scan', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^SD Card \(H:\)/ }).click();
  await page.getByRole('group', { name: 'Card actions' }).getByRole('button', { name: 'Register' }).click();
  const dialog = page.getByRole('dialog', { name: 'Register this card' });
  await dialog.getByRole('button', { name: 'Scan Card' }).click();
  const found = dialog.locator('[aria-label="Found on the card"]');
  await expect(found).toContainText('Allium');
  await expect(found).toContainText('v0.24.0');
  await dialog.getByLabel('Card name').fill('Brick - Allium');
  await dialog.getByRole('button', { name: 'Register card' }).click();
  await expect(dialog).toBeHidden();
  await expect(page.locator('#card-workspace-title')).toHaveText('Brick - Allium');
  await expect(page.getByRole('status').filter({ hasText: 'Card registered' })).toBeVisible();
});

test('compares a list with a card, uploads the missing ROMs, and the card updates', async ({ page }) => {
  await openDemo(page);
  const before = await miyooLastUpload(page);
  await compareListWithMiyoo(page);
  await expect(count(page, 'Only in source')).toHaveText('6');

  await page.getByRole('button', { name: 'Upload ROMs (6)' }).click();
  const review = page.locator('#art-transfer-review');
  await expect(review).toBeVisible();
  await review.getByRole('button', { name: 'Confirm upload' }).click();
  await expect(page.getByRole('status', { name: 'Copy result' })).toContainText('6 ROMs copied');
  await idle(page);
  await openResults(page);
  await expect(count(page, 'Only in source')).toHaveText('0');

  const after = await miyooLastUpload(page);
  expect(after).not.toBe(before);
});

test('removes unlisted ROMs only after the review is confirmed', async ({ page }) => {
  await openDemo(page);
  await compareListWithMiyoo(page);

  await page.getByRole('button', { name: 'Remove Unlisted ROMs…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Remove unlisted ROMs' });
  await expect(dialog.getByRole('list', { name: 'Files to remove' }).getByRole('listitem')).toHaveCount(4);
  await expect(dialog).toContainText('GB/Cloud Sled.gb');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toBeHidden();
  await page.getByRole('button', { name: 'Remove Unlisted ROMs…' }).click();
  await expect(dialog.getByRole('list', { name: 'Files to remove' }).getByRole('listitem')).toHaveCount(4);

  await dialog.getByRole('button', { name: 'Permanently remove' }).click();
  await expect(page.getByText('4 files removed from the SD card.')).toBeVisible();
  await idle(page);
  await page.getByRole('button', { name: 'Remove Unlisted ROMs…' }).click();
  await expect(dialog).toContainText('No unlisted ROM files are eligible for removal on this card.');
  await dialog.getByRole('button', { name: 'Close' }).click();
});

test('scans the BIOS folder and scrapes missing Nintendo 64 box art', async ({ page, monitor }) => {
  await openDemo(page);
  await nav(page, 'BIOS');
  await page.getByRole('button', { name: 'Choose BIOS folder' }).click();
  const gba = page.locator('details.bios-group', { has: page.locator('summary', { hasText: 'Game Boy Advance' }) });
  await gba.locator('summary').click();
  await expect(gba.getByText('gba_bios.bin').first()).toBeVisible();

  await nav(page, 'Art');
  await page.locator('select').filter({ has: page.locator('option[value="n64"]') }).selectOption('n64');
  const requestsBefore = monitor.artRequests.length;
  await page.getByRole('button', { name: 'Scrape Nintendo 64' }).click();
  const run = page.locator('[aria-label="Latest artwork run"]');
  await expect(run).toBeVisible({ timeout: 30_000 });
  const downloaded = run.locator('dt', { hasText: 'Downloaded' }).locator('xpath=following-sibling::dd');
  await expect(downloaded).not.toHaveText('0');
  await expect.poll(() => monitor.artRequests.length).toBeGreaterThan(requestsBefore);
});

test('explains native-only features honestly', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Miyoo Mini Plus - Main/ }).click();
  await page.getByRole('button', { name: 'Open Miyoo Mini Plus - Main in File Explorer' }).click();
  await expect(page.getByText('File Explorer is not available in the browser demo.', { exact: false })).toBeVisible();
  await nav(page, 'Settings');
  await expect(page.getByText('In the browser demo, the window size follows your browser window.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Apply size' })).toHaveCount(0);
});

test('theme changes apply, and Reset demo and reload restore the sample state', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'Settings');
  await page.getByRole('radio', { name: 'Matrix' }).check();
  await expect(page.locator('.app-shell')).toHaveAttribute('data-theme', 'matrix');
  await nav(page, 'ROM Lists');
  await page.getByRole('button', { name: 'Delete list' }).click();
  await page.getByRole('dialog').getByRole('button', { name: /^Delete/ }).click();
  await expect(page.locator('#edit-list option:not([value=""])')).toHaveCount(5);

  await page.getByRole('button', { name: 'Reset demo' }).click();
  await openDemo(page);
  await expect(page.locator('.app-shell')).toHaveAttribute('data-theme', 'retro-vibes');
  await nav(page, 'ROM Lists');
  await expect(page.locator('#edit-list option:not([value=""])')).toHaveCount(6);

  await nav(page, 'Settings');
  await page.getByRole('radio', { name: 'Matrix' }).check();
  await page.reload();
  await openDemo(page);
  await expect(page.locator('.app-shell')).toHaveAttribute('data-theme', 'retro-vibes');
});

test('theme changes stay isolated between browser contexts and use no browser storage', async ({ browser }) => {
  const first = await browser.newContext();
  const second = await browser.newContext();
  const [a, b] = [await first.newPage(), await second.newPage()];
  const monitors = [await watch(a), await watch(b)];
  await openDemo(a);
  await openDemo(b);
  await nav(a, 'Settings');
  await a.getByRole('radio', { name: 'Matrix' }).check();
  await expect(a.locator('.app-shell')).toHaveAttribute('data-theme', 'matrix');
  await b.reload();
  await openDemo(b);
  await expect(b.locator('.app-shell')).toHaveAttribute('data-theme', 'retro-vibes');

  const stored = await a.evaluate(async () => ({
    local: localStorage.length, session: sessionStorage.length,
    databases: (await indexedDB.databases()).length, cookies: document.cookie,
  }));
  expect(stored).toEqual({ local: 0, session: 0, databases: 0, cookies: '' });
  for (const monitor of monitors) expect(monitor.problems).toEqual([]);
  await first.close();
  await second.close();
});

/** The one visible viewport advisory in the demo banner, or null when none shows. */
async function visibleAdvisory(page: Page) {
  const banner = page.getByRole('complementary', { name: 'Demo notice' });
  await expect(banner).toContainText('Live demo');
  const shown: string[] = [];
  for (const advisory of await banner.locator('[data-advisory]').all()) {
    if (await advisory.isVisible()) shown.push((await advisory.getAttribute('data-advisory')) ?? '');
  }
  expect(shown.length, `at most one advisory, saw ${shown.join(', ')}`).toBeLessThanOrEqual(1);
  return shown[0] ?? null;
}

test.describe('viewport advisories in the demo banner', () => {
  test('wide viewports show only the standard banner', async ({ page }) => {
    await openDemo(page);
    expect(await visibleAdvisory(page)).toBeNull();
    await page.setViewportSize({ width: 1050, height: 800 });
    expect(await visibleAdvisory(page)).toBeNull();
  });

  test('narrower desktop widths recommend 1050px', async ({ page }) => {
    await page.setViewportSize({ width: 900, height: 800 });
    await openDemo(page);
    expect(await visibleAdvisory(page)).toBe('desktop');
    await expect(page.locator('[data-advisory="desktop"]')).toContainText('at least 1050px');
    await page.setViewportSize({ width: 760, height: 900 });
    expect(await visibleAdvisory(page)).toBe('desktop');
  });

  test('narrow portrait recommends landscape and keeps Reset demo usable', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openDemo(page);
    expect(await visibleAdvisory(page)).toBe('portrait');
    const portrait = page.locator('[data-advisory="portrait"]');
    await expect(portrait).toContainText('landscape');
    await expect(portrait).toContainText('at least 1050px');
    const reset = page.getByRole('button', { name: 'Reset demo' });
    await expect(reset).toBeVisible();
    await reset.click();
    await expect(page.getByText('368 ROMs in 12 systems')).toBeVisible();
    expect(await visibleAdvisory(page)).toBe('portrait');
  });

  test('rotating and resizing update the advisory without a reload', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openDemo(page);
    await page.evaluate(() => { (window as unknown as { advisoryMarker: boolean }).advisoryMarker = true; });
    expect(await visibleAdvisory(page)).toBe('portrait');

    await page.setViewportSize({ width: 700, height: 390 });
    expect(await visibleAdvisory(page)).toBe('small');
    await expect(page.locator('[data-advisory="small"]')).not.toContainText('landscape');

    await page.setViewportSize({ width: 844, height: 390 });
    expect(await visibleAdvisory(page)).toBe('desktop');

    await page.setViewportSize({ width: 1280, height: 800 });
    expect(await visibleAdvisory(page)).toBeNull();

    await page.setViewportSize({ width: 390, height: 844 });
    expect(await visibleAdvisory(page)).toBe('portrait');
    expect(await page.evaluate(() => (window as unknown as { advisoryMarker?: boolean }).advisoryMarker)).toBe(true);
  });
});

test('copies the BIOS that the uploaded ROMs need in the same upload', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'BIOS');
  await page.getByRole('button', { name: 'Choose BIOS folder' }).click();
  await nav(page, 'Compare');
  const setup = page.getByRole('region', { name: 'Comparison setup' });
  await setup.getByLabel('Source type').selectOption('library');
  await setup.getByLabel('Destination type').selectOption('card');
  await setup.getByLabel('Destination SD card').selectOption('F:\\');
  await page.locator('#sd-firmware').selectOption('onion');
  const include = page.getByRole('checkbox', { name: 'Include BIOS' });
  if (!(await include.isChecked())) await include.check();
  await setup.getByRole('button', { name: /^Compare( again)?$/ }).click();
  await expect(page.locator('#comparison-title')).toBeVisible();
  await idle(page);
  // The BIOS results already cover games that are only in the library, such as PlayStation.
  const biosToggle = page.locator('#bios-results-heading button');
  await expect(biosToggle).toContainText('ready to upload');
  await biosToggle.click();
  await expect(page.locator('#bios-results')).toContainText('PlayStation');

  // A smaller upload: the Pocket Classics list, whose card already has Game Boy games.
  await setup.getByLabel('Source type').selectOption('list');
  await setup.locator('#list').selectOption({ label: 'Pocket Classics · 26 ROMs' });
  await setup.getByRole('button', { name: /^Compare( again)?$/ }).click();
  await expect(page.getByRole('button', { name: 'Upload ROMs (6)' })).toBeVisible();
  await idle(page);
  await page.getByRole('button', { name: 'Upload ROMs (6)' }).click();
  const biosDialog = page.getByRole('dialog', { name: 'Copy BIOS with the ROMs' });
  await expect(biosDialog).toContainText('in the same copy');
  await biosDialog.getByRole('button', { name: 'Copy ROMs and BIOS' }).click();
  const review = page.locator('#art-transfer-review');
  await expect(review).toBeVisible();
  await review.getByRole('button', { name: 'Confirm upload' }).click();
  const result = page.getByRole('status', { name: 'Copy result' });
  await expect(result).toContainText('ROMs copied');
  await expect(result).toContainText('BIOS file');
});
