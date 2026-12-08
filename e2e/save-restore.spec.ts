import type { Page } from '@playwright/test';
import { expect, nav, openDemo, test } from './fixtures';

const ZELDA = 'Legend of Zelda, The - Link\'s Awakening DX (USA, Europe) (Rev 2) (SGB Enhanced) (GB Compatible)';
const GOLD = 'Pokemon - Gold Version (USA, Europe) (SGB Enhanced) (GB Compatible)';
const KONG = 'Donkey Kong (World) (SGB Enhanced)';
const OLD_MIYOO = 'Miyoo Mini - Hand-me-down';
const MAIN = 'Miyoo Mini Plus - Main';
const MAIN_ID = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const RILEY_ID = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c02';

async function openSaves(page: Page) {
  await openDemo(page);
  await nav(page, 'Saves');
  await expect(page.getByRole('heading', { name: 'Saves', exact: true })).toBeVisible();
}

const navigator = (page: Page) => page.getByRole('region', { name: 'Save navigator' });
const gamerSection = (page: Page, name: string) =>
  navigator(page).locator('.saves-gamer').filter({ has: page.getByRole('heading', { name: new RegExp(`^${name}`) }) });
const game = (page: Page, gamer: string, title: string) => gamerSection(page, gamer).locator('.saves-game').filter({ hasText: title });
const versions = (page: Page) => page.getByRole('list', { name: 'Versions', exact: true }).getByRole('listitem');
const restoreDialog = (page: Page) => page.getByRole('dialog', { name: 'Restore save' });

async function openLine(page: Page, gamer: string, title: string, card: string, kind = 'Save ·') {
  await game(page, gamer, title).locator('.save-line-row', { hasText: card }).filter({ hasText: kind }).click();
  await expect(page.locator('#save-detail-title')).toHaveText(title);
}

/** Opens Restore… on a version, picks the destination and gamer, and waits for the review. */
async function review(page: Page, { version = 0, card = MAIN as string | null, gamer = null as string | null } = {}) {
  await versions(page).nth(version).getByRole('button', { name: 'Restore…' }).click();
  const dialog = restoreDialog(page);
  await expect(dialog).toBeVisible();
  if (card) await dialog.getByLabel('Destination card').selectOption({ label: card });
  if (gamer) await dialog.getByLabel('Whose save will this be on the card?').selectOption({ label: gamer });
  await dialog.getByRole('button', { name: 'Review restore' }).click();
  await expect(dialog.getByRole('heading', { name: /^Review:/ })).toBeVisible();
  return dialog;
}

/** Reviews, confirms and runs a restore that is expected to succeed. */
async function restore(page: Page, options: { version?: number; card?: string | null; gamer?: string | null; cross?: boolean } = {}) {
  const dialog = await review(page, options);
  if (options.cross) await dialog.getByRole('checkbox', { name: /^Restore .+'s save for / }).check();
  await dialog.getByRole('checkbox', { name: /I reviewed this restore/ }).check();
  await dialog.getByRole('button', { name: /^Restore \d+ files?$/ }).click();
  await expect(dialog.locator('#restore-report-status')).toContainText(/^Restored to/);
  return dialog;
}

test('restores a battery save to another card with the same verified ROM', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', ZELDA, OLD_MIYOO);
  await versions(page).first().getByRole('button', { name: 'Restore…' }).click();
  const dialog = restoreDialog(page);
  const cards = dialog.getByLabel('Destination card');
  // Unusable cards stay listed with the reason.
  await expect(cards.locator('option', { hasText: 'Retroid Pocket - Archive (not connected)' })).toBeDisabled();
  await expect(cards.locator('option', { hasText: '(not registered)' })).toBeDisabled();
  await cards.selectOption({ label: MAIN });
  const gamer = dialog.getByLabel('Whose save will this be on the card?');
  await expect(gamer).toHaveValue(RILEY_ID);
  await expect(gamer.locator('option', { hasText: 'Grandpa Lou' })).toHaveCount(0);
  await gamer.selectOption({ label: 'Alex' });
  await expect(dialog).toContainText('One-time choice. The card stays assigned to Riley.');
  await dialog.getByRole('button', { name: 'Review restore' }).click();

  await expect(dialog.getByRole('heading', { name: `Review: ${ZELDA} to ${MAIN}` })).toBeFocused();
  await expect(dialog).toContainText('The same game on another card, in the same save format');
  const checks = dialog.getByRole('list', { name: 'Compatibility checks' });
  await expect(checks).toContainText(`Verified ROM identity: ${ZELDA}`);
  await expect(checks).toContainText('Same save format (OnionOS to OnionOS)');
  await expect(checks.getByText('Not met')).toHaveCount(0);
  const files = dialog.getByRole('list', { name: 'Files to restore' });
  await expect(files.getByRole('listitem')).toHaveCount(1);
  await expect(files).toContainText('Add');
  await expect(files).toContainText(`Saves/CurrentProfile/saves/Gambatte/${ZELDA}.srm`);
  await expect(dialog.getByText('Left unchanged on the card (1)')).toBeVisible();
  await expect(dialog.getByRole('list', { name: 'Risks' })).toContainText('An auto-resume save state for this game may load instead');
  await expect(dialog.getByRole('checkbox', { name: /^Restore .+'s save for / })).toHaveCount(0);

  const start = dialog.getByRole('button', { name: 'Restore 1 file' });
  await expect(start).toBeDisabled();
  await dialog.getByRole('checkbox', { name: /I reviewed this restore/ }).check();
  await start.click();
  await expect(dialog.locator('#restore-report-status')).toHaveText(`Restored to ${MAIN} for Alex. Every file was written and verified.`);
  await expect(dialog.getByRole('list', { name: 'Restore results' })).toContainText('Written');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();

  await page.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Sessions' }).click();
  const restores = page.getByRole('list', { name: 'Restores' });
  await expect(restores.getByRole('listitem')).toHaveCount(2);
  await expect(restores.getByRole('listitem').first()).toContainText('Restored');
  await expect(restores.getByRole('listitem').first()).toContainText(`Alex's save to ${MAIN} (another card)`);
  // An earlier restore that never recorded a result is shown as incomplete.
  await expect(restores.getByRole('listitem').last()).toContainText('Incomplete');
  await expect(restores.getByRole('listitem').last()).toContainText('never recorded a result');
});

test('a cross-gamer restore needs confirmation and backs up what it replaces for the destination gamer', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', ZELDA, OLD_MIYOO);
  let dialog = await review(page);
  await expect(dialog).toContainText('Riley (card\'s gamer)');
  const start = dialog.getByRole('button', { name: 'Restore 1 file' });
  await dialog.getByRole('checkbox', { name: /I reviewed this restore/ }).check();
  await expect(start).toBeDisabled();
  await dialog.getByRole('checkbox', { name: 'Restore Alex\'s save for Riley' }).check();
  await start.click();
  await expect(dialog.locator('#restore-report-status')).toContainText(`Restored to ${MAIN} for Riley`);
  await dialog.getByRole('button', { name: 'Close' }).click();

  // Restoring the older version replaces the file, so the card's copy is backed up for Riley first.
  dialog = await review(page, { version: 1 });
  await expect(dialog.getByRole('list', { name: 'Files to restore' })).toContainText('Replace');
  await expect(dialog.getByText('Backed up first for Riley (1)')).toBeVisible();
  await dialog.getByRole('checkbox', { name: 'Restore Alex\'s save for Riley' }).check();
  await dialog.getByRole('checkbox', { name: /I reviewed this restore/ }).check();
  await dialog.getByRole('button', { name: 'Restore 1 file' }).click();
  await expect(dialog.locator('#restore-report-status')).toContainText('Restored to');
  await expect(dialog).toContainText('The replaced files are kept in Riley\'s history.');
  await dialog.getByRole('button', { name: 'View pre-restore backup' }).click();
  const session = page.getByRole('dialog', { name: 'Backup session' });
  await expect(session).toContainText('for Riley');
  await expect(session).toContainText('Pre-restore backup');
  await expect(session).toContainText(`from ${MAIN}`);
  await session.getByRole('button', { name: 'Close' }).click();

  await page.getByRole('group', { name: 'Filter saves' }).getByLabel('Gamer').selectOption({ label: 'Riley' });
  await expect(game(page, 'Riley', ZELDA).locator('.save-line-row', { hasText: MAIN })).toHaveCount(1);
  await page.getByRole('group', { name: 'Filter saves' }).getByLabel('Gamer').selectOption({ label: 'Alex' });
  await expect(game(page, 'Alex', ZELDA).locator('.save-line-row', { hasText: MAIN })).toHaveCount(0);
});

test('rolls a card back to an earlier version and keeps the replaced one', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', ZELDA, OLD_MIYOO);
  let dialog = await restore(page, { cross: true });
  await dialog.getByRole('button', { name: 'Close' }).click();
  dialog = await restore(page, { version: 1, cross: true });
  await dialog.getByRole('button', { name: 'Close' }).click();

  await openLine(page, 'Riley', ZELDA, MAIN);
  await expect(versions(page)).toHaveCount(1);
  await expect(versions(page).first()).toContainText('Pre-restore backup');
  await versions(page).first().getByRole('button', { name: 'Restore…' }).click();
  // The line's own card is preselected, with its gamer.
  await expect(dialog.getByLabel('Destination card')).toHaveValue(MAIN_ID);
  await expect(dialog.getByLabel('Whose save will this be on the card?')).toHaveValue(RILEY_ID);
  await dialog.getByRole('button', { name: 'Review restore' }).click();
  await expect(dialog).toContainText('Back to the same card, profile and save folder');
  await expect(dialog.getByRole('list', { name: 'Compatibility checks' })).toContainText('Same card the save was backed up from');
  await expect(dialog.getByRole('list', { name: 'Files to restore' })).toContainText('Replace');
  await expect(dialog.getByRole('checkbox', { name: /^Restore .+'s save for / })).toHaveCount(0);
  await dialog.getByRole('checkbox', { name: /I reviewed this restore/ }).check();
  await dialog.getByRole('button', { name: 'Restore 1 file' }).click();
  await expect(dialog.locator('#restore-report-status')).toHaveText(`Restored to ${MAIN} for Riley. Every file was written and verified.`);
  await dialog.getByRole('button', { name: 'Close' }).click();

  // The rolled-back contents were captured first, as a new version for the card's gamer.
  await expect(versions(page)).toHaveCount(2);
  await expect(versions(page).first()).toContainText('Pre-restore backup');
  await page.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Sessions' }).click();
  const sessions = page.getByRole('list', { name: 'Backup sessions' });
  await expect(sessions.getByRole('listitem').filter({ hasText: 'Pre-restore backup' })).toHaveCount(2);
  await expect(sessions.getByRole('listitem').first()).toContainText(`Riley · ${MAIN}`);
  await expect(page.getByRole('list', { name: 'Restores' }).getByRole('listitem').first()).toContainText('(same card)');
});

test('a save state cannot move between cards and offers export instead', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', GOLD, OLD_MIYOO, 'State ·');
  const dialog = await review(page);
  await expect(dialog.getByRole('alert')).toContainText('Save states cannot be moved between cards. Export the version instead.');
  await expect(dialog.getByRole('list', { name: 'Compatibility checks' })).toContainText('Not met');
  await expect(dialog.getByRole('button', { name: /^Restore \d+ files?$/ })).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Export…' }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole('dialog', { name: 'Export save' })).toBeVisible();
});

test('another revision of the game on the destination blocks the restore', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', KONG, OLD_MIYOO);
  const dialog = await review(page);
  await expect(dialog.getByRole('alert')).toContainText('The destination card has a different revision of this game.');
  await expect(dialog.getByRole('button', { name: /^Restore \d+ files?$/ })).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Export…' })).toBeVisible();
  await dialog.getByRole('button', { name: 'Back' }).click();
  await expect(dialog.getByLabel('Destination card')).toBeFocused();
});

test('Restore a save… on SD Cards preselects the card as the destination', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Miyoo Mini Plus - Main/ }).click();
  await page.locator('section[aria-labelledby="card-backups-title"]').getByRole('button', { name: 'Restore a save…' }).click();
  await expect(page.getByRole('navigation', { name: 'Workspace' }).getByRole('button', { name: 'Saves', exact: true })).toHaveAttribute('aria-current', 'page');
  // The card has no backups of its own yet, so every card is shown.
  await expect(page.getByText('No backups from this card yet. Showing every card.')).toBeVisible();
  await expect(page.locator('.restore-destination')).toContainText(`Restoring to ${MAIN}`);
  await openLine(page, 'Alex', ZELDA, OLD_MIYOO);
  await versions(page).first().getByRole('button', { name: 'Restore…' }).click();
  await expect(restoreDialog(page).getByLabel('Destination card')).toHaveValue(MAIN_ID);

  // A disconnected card cannot be a destination.
  await restoreDialog(page).getByRole('button', { name: 'Cancel' }).click();
  await nav(page, 'SD Cards');
  // Scoped to the card navigator: the Saves page's rows may still be leaving the page.
  await page.getByRole('region', { name: 'Card navigator' }).getByRole('button', { name: /^Retroid Pocket - Archive/ }).click();
  await expect(page.locator('section[aria-labelledby="card-backups-title"]').getByRole('button', { name: 'Restore a save…' })).toBeDisabled();
});

test('the restore review fits a narrow window without horizontal scrolling', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 860 });
  await openSaves(page);
  await openLine(page, 'Alex', ZELDA, OLD_MIYOO);
  const dialog = await review(page);
  await expect(dialog.getByRole('list', { name: 'Files to restore' })).toBeVisible();
  expect(await dialog.evaluate(element => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await page.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Sessions' }).click();
  await expect(page.getByRole('list', { name: 'Restores' })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
});

test('Reset demo restores the seeded cards and restore history', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', ZELDA, OLD_MIYOO);
  const dialog = await restore(page, { cross: true });
  await dialog.getByRole('button', { name: 'Close' }).click();

  await page.getByRole('button', { name: 'Reset demo' }).click();
  await openSaves(page);
  await page.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Sessions' }).click();
  await expect(page.getByRole('list', { name: 'Restores' }).getByRole('listitem')).toHaveCount(1);
  await expect(page.getByRole('list', { name: 'Restores' })).toContainText('Incomplete');
  await expect(page.getByRole('list', { name: 'Backup sessions' }).getByRole('listitem')).toHaveCount(10);
  // The card's restored file is gone again: the same restore would add it.
  await page.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Saves' }).click();
  await openLine(page, 'Alex', ZELDA, OLD_MIYOO);
  const again = await review(page);
  await expect(again.getByRole('list', { name: 'Files to restore' })).toContainText('Add');
});
