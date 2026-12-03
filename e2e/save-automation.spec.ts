import type { Page } from '@playwright/test';
import { expect, nav, openDemo, test } from './fixtures';

const GOLD = 'Pokemon - Gold Version (USA, Europe) (SGB Enhanced) (GB Compatible)';
const OLD_MIYOO = 'Miyoo Mini - Hand-me-down';
const MIYOO = 'Miyoo Mini Plus - Main';

const gamerSection = (page: Page) => page.locator('section[aria-labelledby="card-gamer-title"]');
const autoStatus = (page: Page, card = MIYOO) => page.getByRole('group', { name: `Automatic backups for ${card}` });
const history = (page: Page) => page.locator('section[aria-labelledby="card-backups-title"]').getByRole('list', { name: 'Recent backups from this card' });
const saveBackups = (page: Page) => page.locator('section[aria-labelledby="settings-save-backups-title"]');

async function openCard(page: Page, name = MIYOO) {
  await nav(page, 'SD Cards');
  await page.getByRole('region', { name: 'Card navigator' }).getByRole('button', { name: new RegExp(`^${name}`) }).click();
  await expect(page.locator('#card-workspace-title')).toHaveText(name);
}

async function openGold(page: Page) {
  await nav(page, 'Saves');
  const navigator = page.getByRole('region', { name: 'Save navigator' });
  const alex = navigator.locator('.saves-gamer').filter({ has: page.getByRole('heading', { name: /^Alex/ }) });
  await alex.locator('.saves-game').filter({ hasText: GOLD }).locator('.save-line-row', { hasText: OLD_MIYOO }).filter({ hasText: 'Save ·' }).click();
  return page.getByRole('list', { name: 'Versions', exact: true }).getByRole('listitem');
}

async function pinOldestGold(page: Page) {
  const versions = await openGold(page);
  await expect(versions).toHaveCount(4);
  await versions.nth(3).getByRole('button', { name: 'Pin', exact: true }).click();
  await expect(versions.nth(3)).toContainText('Pinned');
  return versions;
}

test('backs up a card automatically when it is confirmed and each time it is inserted', async ({ page }) => {
  await openDemo(page);
  await openCard(page);
  const gamer = gamerSection(page);
  await expect(gamer).toContainText('While ROMnomicon is open, each time this card is connected');
  await expect(autoStatus(page)).toHaveCount(0);
  await expect(gamer.getByRole('button', { name: 'Back up now' })).toHaveCount(0);

  // Confirming automatic backups on a connected card counts as its connection.
  await gamer.getByLabel('Allow automatic backups').check();
  await expect(autoStatus(page)).toContainText('Backed up');
  await expect(autoStatus(page)).toContainText('Done for this connection');
  await expect(history(page).getByRole('listitem')).toHaveCount(1);
  await expect(history(page).getByRole('listitem').first()).toContainText('Automatic');

  // Simulated removal and insertion (demo only): one more attempt for the new connection.
  await gamer.getByRole('button', { name: 'Simulate removing card' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'was removed (simulated)' })).toBeVisible();
  const insert = gamer.getByRole('button', { name: 'Simulate inserting card' });
  await expect(insert).toBeFocused();
  await expect(autoStatus(page)).toContainText('Waiting for the card to be connected');
  await expect(gamer.getByRole('button', { name: 'Back up now' })).toBeDisabled();
  await insert.click();
  await expect(gamer.getByRole('button', { name: 'Simulate removing card' })).toBeFocused();
  await expect(autoStatus(page)).toContainText('No changes');
  await expect(history(page).getByRole('listitem')).toHaveCount(2);

  // An explicit retry runs once more.
  await gamer.getByRole('button', { name: 'Back up now' }).click();
  await expect(history(page).getByRole('listitem')).toHaveCount(3);
  await expect(autoStatus(page)).toContainText('Last successful backup');

  await nav(page, 'Saves');
  await page.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Sessions' }).click();
  const sessions = page.getByRole('list', { name: 'Backup sessions' });
  await expect(sessions.getByRole('listitem').first()).toContainText('Automatic');
  await sessions.getByRole('button').first().click();
  await expect(page.getByRole('dialog', { name: 'Backup session' })).toContainText('Automatic backup: made when the card was connected');
});

test('shared and unassigned cards cannot opt in, and archiving the gamer turns it off', async ({ page }) => {
  await openDemo(page);
  await openCard(page, 'RG35XX Plus - Travel');
  const gamer = gamerSection(page);
  await expect(gamer.getByLabel('Allow automatic backups')).toBeDisabled();
  // Inserting a card without automatic backups backs nothing up.
  await gamer.getByRole('button', { name: 'Simulate removing card' }).click();
  await gamer.getByRole('button', { name: 'Simulate inserting card' }).click();
  await expect(page.locator('section[aria-labelledby="card-backups-title"]')).toContainText('No backups from this card yet.');
  await expect(autoStatus(page, 'RG35XX Plus - Travel')).toHaveCount(0);

  await openCard(page);
  await gamer.getByLabel(`Gamer for ${MIYOO}`).selectOption({ label: 'Unassigned' });
  await expect(gamer.locator('.card-gamer-current')).toContainText('Unassigned');
  await expect(gamer.getByLabel('Allow automatic backups')).toBeDisabled();
  await gamer.getByLabel(`Gamer for ${MIYOO}`).selectOption({ label: 'Riley' });
  await gamer.getByLabel('Allow automatic backups').check();
  await expect(autoStatus(page)).toContainText('Backed up');

  await nav(page, 'Settings');
  const gamers = page.locator('section[aria-labelledby="settings-gamers-title"]');
  await gamers.getByRole('button', { name: 'Archive Riley' }).click();
  await page.getByRole('dialog', { name: 'Archive Riley?' }).getByRole('button', { name: 'Archive gamer' }).click();
  await expect(gamers.getByRole('status').filter({ hasText: 'Riley was archived' })).toBeVisible();

  await openCard(page);
  await expect(gamer.getByLabel('Allow automatic backups')).not.toBeChecked();
  await expect(autoStatus(page)).toContainText('Off');
  await expect(gamer.getByRole('button', { name: 'Back up now' })).toHaveCount(0);
});

test('previews and runs a retention cleanup that keeps pinned and latest versions', async ({ page }) => {
  await openDemo(page);
  const versions = await pinOldestGold(page);

  await nav(page, 'Settings');
  const section = saveBackups(page);
  await expect(section).toContainText('Up to 20 versions per save are kept');
  const auto = section.getByLabel('Apply this policy automatically after each complete backup');
  await expect(auto).toBeDisabled();
  await section.getByLabel('Versions to keep per save').fill('0');
  await expect(section.getByText('Enter a whole number from 1 to 1000.')).toBeVisible();
  await expect(section.getByRole('button', { name: 'Preview cleanup…' })).toBeDisabled();
  await section.getByLabel('Versions to keep per save').fill('2');

  await section.getByRole('button', { name: 'Preview cleanup…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Clean up save history' });
  await expect(dialog.getByRole('status')).toContainText('1 version would leave the history');
  await expect(dialog.locator('.backup-counts')).toContainText('Kept: pinned1');
  await expect(dialog.locator('.backup-counts')).toContainText('Kept: latest0');
  const list = dialog.getByRole('list', { name: 'Versions that would be removed' });
  await expect(list.getByRole('listitem')).toHaveCount(1);
  await expect(list).toContainText(GOLD);
  await expect(list).toContainText('Over the version limit');
  await dialog.getByRole('button', { name: 'Clean up now' }).click();
  await expect(dialog.getByRole('status')).toContainText('Cleanup finished: 1 version removed');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();

  // The preview of these limits now allows automatic cleanup; a stricter limit needs a new preview.
  await expect(auto).toBeEnabled();
  await auto.check();
  await section.getByRole('button', { name: 'Save policy' }).click();
  await expect(section.getByRole('status').filter({ hasText: 'Policy saved. Nothing was removed.' })).toBeVisible();
  await expect(section).toContainText('Cleanup runs automatically after each complete backup.');
  await section.getByLabel('Versions to keep per save').fill('1');
  await expect(section.getByText('Preview the cleanup for this policy first.')).toBeVisible();
  await expect(section.getByRole('button', { name: 'Save policy' })).toBeDisabled();

  // The removed version is gone from the Saves timeline; pinned and latest stay.
  await openGold(page);
  await expect(versions).toHaveCount(3);
  await expect(versions.first()).toContainText('Latest');
  await expect(versions.nth(2)).toContainText('Pinned');
});

test('shows storage per gamer and checks stored saves, also in a narrow window', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 860 });
  await openDemo(page);
  await nav(page, 'Settings');
  const section = saveBackups(page);
  const table = section.getByRole('table', { name: 'Storage' });
  await expect(table.getByRole('row')).toHaveCount(5);
  await expect(table.getByRole('row', { name: /Grandpa Lou/ })).toContainText('Archived');
  await section.getByRole('button', { name: 'Check stored saves' }).click();
  await expect(section.getByRole('status').filter({ hasText: /All \d+ stored files are intact\./ })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);

  await section.getByRole('button', { name: 'Preview cleanup…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Clean up save history' });
  await expect(dialog.getByRole('status')).toContainText('Nothing to remove');
  await expect(dialog.getByRole('button', { name: 'Clean up now' })).toBeDisabled();
  expect(await dialog.evaluate(element => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
  await dialog.getByRole('button', { name: 'Close' }).click();

  await openCard(page);
  await gamerSection(page).getByLabel('Allow automatic backups').check();
  await expect(autoStatus(page)).toContainText('Backed up');
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
});

test('Reset demo restores the seed: no automatic backups and the default policy', async ({ page }) => {
  await openDemo(page);
  await openCard(page);
  await gamerSection(page).getByLabel('Allow automatic backups').check();
  await expect(autoStatus(page)).toContainText('Backed up');
  await nav(page, 'Settings');
  await saveBackups(page).getByRole('radio', { name: 'Keep every version' }).check();
  await saveBackups(page).getByRole('button', { name: 'Save policy' }).click();
  await expect(saveBackups(page)).toContainText('Every version is kept');

  await page.getByRole('button', { name: 'Reset demo' }).click();
  await openDemo(page);
  await nav(page, 'Settings');
  await expect(saveBackups(page)).toContainText('Up to 20 versions per save are kept');
  await openCard(page);
  await expect(gamerSection(page).getByLabel('Allow automatic backups')).not.toBeChecked();
  await expect(autoStatus(page)).toHaveCount(0);
  await expect(page.locator('section[aria-labelledby="card-backups-title"]')).toContainText('No backups from this card yet.');
});
