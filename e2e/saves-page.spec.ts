import type { Page } from '@playwright/test';
import { expect, idle, nav, openDemo, test } from './fixtures';

const GOLD = 'Pokemon - Gold Version (USA, Europe) (SGB Enhanced) (GB Compatible)';
const OLD_MIYOO = 'Miyoo Mini - Hand-me-down';
const RETROID_ID = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b04';

async function openSaves(page: Page) {
  await openDemo(page);
  await nav(page, 'Saves');
  await expect(page.getByRole('heading', { name: 'Saves', exact: true })).toBeVisible();
}

const navigator = (page: Page) => page.getByRole('region', { name: 'Save navigator' });
const gamerSection = (page: Page, name: string) =>
  navigator(page).locator('.saves-gamer').filter({ has: page.getByRole('heading', { name: new RegExp(`^${name}`) }) });
const game = (page: Page, gamer: string, title: string) => gamerSection(page, gamer).locator('.saves-game').filter({ hasText: title });

async function openLine(page: Page, gamer: string, title: string, card: string, kind = 'Save ·') {
  await game(page, gamer, title).locator('.save-line-row', { hasText: card }).filter({ hasText: kind }).click();
  await expect(page.locator('#save-detail-title')).toHaveText(title);
}

const versions = (page: Page) => page.getByRole('list', { name: 'Versions', exact: true }).getByRole('listitem');

test('keeps each gamer\'s history apart and shows divergent sources of one game', async ({ page }) => {
  await openSaves(page);
  const filter = page.getByRole('group', { name: 'Filter saves' });
  // Archived gamers and forgotten cards are labelled in the filters.
  await expect(filter.getByLabel('Gamer').locator('option', { hasText: 'Grandpa Lou (archived)' })).toHaveCount(1);
  await expect(filter.getByLabel('Card').locator('option', { hasText: `${OLD_MIYOO} (forgotten)` })).toHaveCount(1);

  await filter.getByLabel('Gamer').selectOption({ label: 'Alex' });
  await expect(navigator(page).locator('.saves-gamer')).toHaveCount(1);
  const alexGold = game(page, 'Alex', GOLD);
  // The save from each card and the state are separate lines.
  await expect(alexGold.locator('.save-line-row')).toHaveCount(3);
  await expect(alexGold).toContainText('3 separate histories');

  await filter.getByLabel('Gamer').selectOption({ label: 'Riley' });
  await expect(navigator(page).locator('.saves-gamer')).toHaveCount(1);
  await expect(game(page, 'Riley', GOLD).locator('.save-line-row')).toHaveCount(1);
  await expect(navigator(page).locator('.save-line-row', { hasText: OLD_MIYOO })).toHaveCount(0);

  // Two sources for one game stay separate; neither is "the" correct save.
  await filter.getByLabel('Gamer').selectOption({ label: 'Alex' });
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  const detail = page.locator('#save-detail');
  await expect(detail).toContainText('Each card and firmware profile keeps its own history line');
  await expect(detail).toContainText('This card is no longer registered on this PC');
  const others = detail.getByRole('list', { name: 'Other histories of this game' });
  await expect(others.getByRole('listitem')).toHaveCount(3);
  await expect(others).toContainText('Alex · Retroid Pocket - Archive');
  await expect(others).toContainText('Riley · TrimUI Brick - Loaner');
  await expect(versions(page)).toHaveCount(4);
  await expect(versions(page).nth(1)).toContainText('Returned to earlier contents');
  await expect(versions(page).first()).toContainText('With companion: Clock');
  await expect(detail).toContainText('Anything it replaces is backed up first');
  await expect(versions(page).first().getByRole('button', { name: 'Restore…' })).toBeVisible();

  await others.getByRole('button', { name: 'Alex · Retroid Pocket - Archive' }).click();
  await expect(detail).toContainText('RetroArch/saves/Gambatte/');
  await expect(detail.getByRole('button', { name: 'Open card' })).toBeVisible();
  await detail.getByRole('button', { name: 'Open card' }).click();
  await expect(page.getByRole('navigation', { name: 'Workspace' }).getByRole('button', { name: 'SD Cards' })).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('#card-workspace-title')).toHaveText('Retroid Pocket - Archive');
});

test('summarizes a partial backup session', async ({ page }) => {
  await openSaves(page);
  await page.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Sessions' }).click();
  const sessions = page.getByRole('list', { name: 'Backup sessions' });
  await expect(sessions.getByRole('listitem')).toHaveCount(10);
  await expect(sessions).toContainText('Interrupted');
  await sessions.getByRole('button').filter({ hasText: 'Partial' }).click();
  const dialog = page.getByRole('dialog', { name: 'Backup session' });
  await expect(dialog.getByRole('status')).toContainText('Partial. Some files could not be copied');
  await expect(dialog.locator('.backup-counts')).toContainText('Failed1');
  await expect(dialog).toContainText('Warnings (2)');
  await expect(dialog).toContainText('The file could not be read from the card (I/O error)');
  await expect(dialog).toContainText(`from ${OLD_MIYOO}`);
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();
});

test('pins and notes survive leaving the page, and Reset demo clears them', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  const oldest = versions(page).last();
  await oldest.getByRole('button', { name: 'Add label or note…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Label and note' });
  await dialog.getByLabel('Label').fill('Before the Elite Four');
  await dialog.getByLabel('Note').fill('Full team at level 50.');
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect(dialog).toBeHidden();
  await versions(page).nth(1).getByRole('button', { name: 'Pin', exact: true }).click();
  await expect(versions(page).nth(1)).toContainText('Pinned');

  await nav(page, 'Library');
  await expect(page.getByText('368 ROMs in 12 systems')).toBeVisible();
  await idle(page);
  await nav(page, 'Saves');
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  await expect(versions(page).last()).toContainText('Before the Elite Four');
  await expect(versions(page).last()).toContainText('Full team at level 50.');
  await expect(versions(page).nth(1)).toContainText('Pinned');
  await expect(game(page, 'Alex', GOLD).locator('.save-line-row', { hasText: OLD_MIYOO }).filter({ hasText: 'Save ·' })).toContainText('1 pinned');

  await page.getByRole('button', { name: 'Reset demo' }).click();
  await openSaves(page);
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  await expect(versions(page).nth(1)).not.toContainText('Pinned');
  await expect(page.locator('#save-detail')).not.toContainText('Before the Elite Four');
});

test('associates an unmatched save with a library ROM after a review', async ({ page }) => {
  await openSaves(page);
  await page.getByRole('group', { name: 'Filter saves' }).getByLabel('Match').selectOption({ label: 'Unmatched' });
  await openLine(page, 'Riley', 'Mario Kart SC (Fan Translation).gba', 'TrimUI Brick - Loaner');
  const detail = page.locator('#save-detail');
  await expect(detail).toContainText('No verified ROM matches this save');
  await detail.getByRole('button', { name: 'Associate ROM…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Associate a library ROM' });
  await dialog.getByLabel('Search library ROMs').fill('Mario Kart');
  await dialog.getByRole('listbox', { name: 'Library ROM' }).selectOption({ label: 'Mario Kart - Super Circuit (USA).gba' });
  await dialog.getByRole('button', { name: 'Review' }).click();
  await expect(dialog).toContainText('will be shown as Mario Kart - Super Circuit (USA)');
  await expect(dialog).toContainText('The detected name and every stored version stay as they are');
  await dialog.getByRole('button', { name: 'Associate', exact: true }).click();
  await expect(dialog).toBeHidden();
  await expect(page.locator('#save-detail-title')).toHaveText('Mario Kart - Super Circuit (USA)');
  await expect(detail.locator('.card-workspace-status')).toContainText('Associated');
  await expect(detail).toContainText('Mario Kart SC (Fan Translation).gba');
  await detail.getByRole('button', { name: 'Clear association' }).click();
  await expect(page.locator('#save-detail-title')).toHaveText('Mario Kart SC (Fan Translation).gba');
});

test('exports a version once and refuses to overwrite it', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  await versions(page).first().getByRole('button', { name: 'Export…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Export save' });
  await expect(dialog.getByLabel('Include companion files (1)')).toBeChecked();
  await dialog.getByRole('button', { name: 'Choose folder and export…' }).click();
  await expect(dialog.getByRole('status')).toContainText('Exported 2 files');
  const written = dialog.getByRole('list', { name: 'Files written' });
  await expect(written).toContainText(`C:\\Demo\\Save exports\\${GOLD}.srm`);
  await expect(written).toContainText(`C:\\Demo\\Save exports\\${GOLD}.rtc`);
  await dialog.getByRole('button', { name: 'Close' }).click();

  await versions(page).first().getByRole('button', { name: 'Export…' }).click();
  await dialog.getByLabel('Include companion files (1)').uncheck();
  await dialog.getByRole('button', { name: 'Choose folder and export…' }).click();
  await expect(dialog.getByRole('alert')).toContainText('already has');
  await expect(dialog.getByRole('alert')).toContainText('nothing was exported.');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toBeHidden();
});

test('previews removing historical versions and keeps the latest', async ({ page }) => {
  await openSaves(page);
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  const detail = page.locator('#save-detail');
  const remove = detail.getByRole('button', { name: 'Remove from history…' });
  await expect(remove).toBeDisabled();
  await versions(page).first().getByRole('checkbox').check();
  await versions(page).last().getByRole('checkbox').check();
  await remove.click();
  const dialog = page.getByRole('dialog', { name: 'Remove versions from history' });
  await expect(dialog).toContainText('stored copies stay in the library until retention cleanup');
  await expect(dialog.getByRole('list', { name: 'Versions kept' })).toContainText('Latest version');
  await expect(dialog.getByRole('list', { name: 'Versions to remove' }).getByRole('listitem')).toHaveCount(1);
  await dialog.getByRole('button', { name: 'Remove 1 version' }).click();
  await expect(dialog).toBeHidden();
  await expect(versions(page)).toHaveCount(3);
  await expect(versions(page).first()).toContainText('Latest');
  await expect(detail).toContainText('1 earlier version was removed from this history.');
  await expect(page.getByRole('status').filter({ hasText: 'Stored copies stay in the library' })).toBeVisible();
});

test('opens a card\'s history from SD Cards', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Retroid Pocket - Archive/ }).click();
  await page.locator('section[aria-labelledby="card-backups-title"]').getByRole('button', { name: 'View in Saves' }).click();
  await expect(page.getByRole('navigation', { name: 'Workspace' }).getByRole('button', { name: 'Saves', exact: true })).toHaveAttribute('aria-current', 'page');
  const filter = page.getByRole('group', { name: 'Filter saves' });
  await expect(filter.getByLabel('Card')).toHaveValue(RETROID_ID);
  const rows = navigator(page).locator('.save-line-row');
  await expect(rows).toHaveCount(4);
  for (const text of await rows.allTextContents()) expect(text).toContain('Retroid Pocket - Archive');
  // Grandpa Lou is archived; his history stays visible.
  await expect(gamerSection(page, 'Grandpa Lou')).toContainText('Archived');
  await expect(navigator(page).locator('.save-line-row', { hasText: 'Missing on card' })).toHaveCount(1);
});

test('fits a narrow window without horizontal scrolling', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 860 });
  await openSaves(page);
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(1);
  const panel = page.locator('.saves-panel');
  expect(await panel.evaluate(element => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
  await page.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Sessions' }).click();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
});
