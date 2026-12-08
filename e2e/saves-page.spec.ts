import { expect, idle, nav, openDemo, test } from './fixtures';
import {
  activity, chooseGamer, detail, gameRow, gamerSwitcher, gamesList, histories, openActivity, openGame, openLine, openSaves, showFilters, versions,
} from './saves-helpers';

const GOLD = 'Pokemon - Gold Version (USA, Europe) (SGB Enhanced) (GB Compatible)';
const KART = 'Mario Kart SC (Fan Translation).gba';
const OLD_MIYOO = 'Miyoo Mini - Hand-me-down';
const RETROID = 'Retroid Pocket - Archive';
const RETROID_ID = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b04';

test('lists games first and keeps each gamer\'s divergent histories of one game apart', async ({ page }) => {
  await openSaves(page);
  // All gamers is the default; archived gamers are labelled.
  await expect(gamerSwitcher(page).getByRole('button', { name: 'All gamers' })).toHaveAttribute('aria-pressed', 'true');
  await expect(gamerSwitcher(page).getByRole('button', { name: /^Grandpa Lou/ })).toContainText('Archived');
  // Filters stay collapsed until asked for; forgotten cards are labelled there.
  await expect(page.getByRole('group', { name: 'Filter saves' })).toBeHidden();
  const filter = await showFilters(page);
  await expect(filter.getByLabel('Card').locator('option', { hasText: `${OLD_MIYOO} (forgotten)` })).toHaveCount(1);

  // One game row for Pokemon Gold, with its separate histories and gamers.
  await expect(gameRow(page, GOLD)).toHaveCount(1);
  await expect(gameRow(page, GOLD)).toContainText('4 histories · 2 gamers');
  await openGame(page, GOLD);
  // The game's histories are grouped by gamer; none is chosen for the owner.
  await expect(histories(page, 'Alex').locator('.save-line-row')).toHaveCount(3);
  await expect(histories(page, 'Riley').locator('.save-line-row')).toHaveCount(1);
  await expect(detail(page)).toContainText('They are never merged, and none of them is the one correct save.');
  await expect(page.locator('#save-versions-panel')).toContainText('Choose a history above to see its versions.');
  await expect(detail(page).getByRole('button', { name: 'Restore…' })).toHaveCount(0);

  // Riley's view shows only Riley's history, and opens it because there is nothing else to choose.
  await chooseGamer(page, 'Riley');
  await expect(histories(page, 'Riley')).toHaveCount(1);
  await expect(histories(page, 'Alex')).toHaveCount(0);
  await expect(detail(page).locator('.save-line-row', { hasText: OLD_MIYOO })).toHaveCount(0);
  await expect(page.locator('#save-versions-title')).toBeVisible();
  await expect(detail(page).locator('.saves-versions-head')).toContainText('Riley · TrimUI Brick - Loaner');

  // Switching to Alex drops Riley's selected history and its restore actions; the game stays selected.
  await chooseGamer(page, 'Alex');
  await expect(page.locator('#save-detail-title')).toHaveText(GOLD);
  await expect(histories(page, 'Alex').locator('.save-line-row')).toHaveCount(3);
  await expect(page.locator('#save-versions-panel')).toContainText('Choose a history above');
  await expect(detail(page).getByRole('button', { name: 'Restore…' })).toHaveCount(0);

  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  await expect(detail(page)).toContainText('This card is no longer registered on this PC');
  await expect(versions(page)).toHaveCount(4);
  await expect(versions(page).first()).toContainText('Latest');
  await expect(versions(page).nth(1)).toContainText('Returned to earlier contents');
  await expect(versions(page).first()).toContainText('With companion: Clock');
  await expect(detail(page)).toContainText('Anything it replaces is backed up first');
  await expect(versions(page).first().getByRole('button', { name: 'Restore…' })).toBeVisible();

  // Another source of the same game is its own history, with its details behind a disclosure.
  await openLine(page, 'Alex', GOLD, RETROID);
  const technical = detail(page).locator('details.saves-tech');
  await expect(technical.getByText('RetroArch/saves/Gambatte/', { exact: false })).toBeHidden();
  await technical.getByText('Source & technical details').click();
  await expect(technical.getByText('RetroArch/saves/Gambatte/', { exact: false })).toBeVisible();
  await expect(technical).toContainText('Latest SHA-256');
  await detail(page).getByRole('button', { name: 'Open card' }).click();
  await expect(page.getByRole('navigation', { name: 'Workspace' }).getByRole('button', { name: 'SD Cards' })).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('#card-workspace-title')).toHaveText(RETROID);
});

test('searches, filters and sorts the game list, keeping the selection coherent', async ({ page }) => {
  await openSaves(page);
  const games = gamesList(page).locator('.saves-game-row');
  await expect(games.first()).toContainText('Donkey Kong');
  await page.locator('.saves-sort select').selectOption({ label: 'Most recent' });
  await expect(games.first()).toContainText(GOLD);

  // Unmatched saves stay their own entry and are labelled.
  await expect(gameRow(page, KART)).toContainText('Unmatched');

  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  // Search covers card names; the selected history stays while it still matches.
  await page.getByRole('searchbox', { name: 'Search games or saves' }).fill('hand-me-down');
  await expect(page.locator('#saves-panel-browse .saves-filter-summary')).toContainText('of 13');
  await expect(versions(page)).toHaveCount(4);

  // A filter that hides the selected history removes its versions and restore actions.
  const filter = await showFilters(page);
  await filter.getByLabel('Type').selectOption({ label: 'Save states' });
  await expect(page.getByRole('button', { name: /^Filters/ })).toContainText('1 active');
  await expect(page.locator('#save-versions-panel')).not.toContainText('Version history');
  await expect(detail(page).getByRole('button', { name: 'Restore…' })).toHaveCount(0);

  await filter.getByLabel('System').selectOption('gba');
  await expect(gamesList(page)).toContainText('No games match these filters.');
  await expect(page.locator('#save-detail-title')).toHaveText('No game selected');
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(page.getByRole('searchbox', { name: 'Search games or saves' })).toHaveValue('');
  await expect(page.locator('#saves-panel-browse .saves-filter-summary')).toContainText('9 games · 13 histories');

  // A gamer without history says so.
  await chooseGamer(page, 'Sam');
  await expect(gamesList(page)).toContainText('Sam has no backed-up saves yet.');
});

test('the activity feed combines backups and restores with filters and navigation', async ({ page }) => {
  await openSaves(page);
  await openActivity(page);
  await expect(activity(page)).toHaveCount(11);
  await expect(page.locator('#saves-panel-activity')).toContainText('3 operations did not finish cleanly');
  await expect(activity(page).filter({ hasText: 'Restore ·' })).toContainText('Incomplete');
  await expect(activity(page).filter({ hasText: 'Interrupted' })).toContainText('Save backup cancelled.');

  const filters = page.getByRole('group', { name: 'Filter activity' });
  await filters.getByLabel('Status').selectOption({ label: 'Needs attention' });
  await expect(activity(page)).toHaveCount(3);
  await filters.getByLabel('Type').selectOption({ label: 'Manual backups' });
  await expect(activity(page)).toHaveCount(2);
  const partial = activity(page).filter({ hasText: 'Partial' });
  await expect(partial).toContainText('2 warnings recorded at the time');
  await partial.getByRole('button', { name: 'View details' }).click();
  const dialog = page.getByRole('dialog', { name: 'Backup session' });
  await expect(dialog.getByRole('status')).toContainText('Partial. Some files could not be copied');
  await expect(dialog.locator('.backup-counts')).toContainText('Failed1');
  await expect(dialog).toContainText('Warnings (2)');
  await expect(dialog).toContainText('The file could not be read from the card (I/O error)');
  await expect(dialog).toContainText(`from ${OLD_MIYOO}`);
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();

  // A session leads to that gamer's saves from its card.
  await partial.getByRole('button', { name: 'Show saves from this card' }).click();
  await expect(page.getByRole('tab', { name: 'Browse saves' })).toHaveAttribute('aria-selected', 'true');
  await expect(gamerSwitcher(page).getByRole('button', { name: 'Alex', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('group', { name: 'Filter saves' }).getByLabel('Card')).toHaveValue('6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b0a');

  // A restore leads to the history it restored, shown under its owner.
  await openActivity(page);
  await filters.getByRole('combobox', { name: 'Type' }).selectOption({ label: 'Restores' });
  await filters.getByLabel('Status').selectOption({ label: 'Any status' });
  await expect(activity(page)).toHaveCount(1);
  await activity(page).getByRole('button', { name: 'Show restored save' }).click();
  await expect(page.locator('#save-detail-title')).toHaveText('Super Metroid (Japan, USA) (En,Ja)');
  await expect(histories(page, 'Alex').locator('.save-line-row[aria-current="true"]')).toContainText(RETROID);
  await expect(versions(page).first()).toBeVisible();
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
  await expect(histories(page, 'Alex').locator('.save-line-row', { hasText: OLD_MIYOO }).filter({ hasText: 'Save ·' })).toContainText('1 pinned');

  await page.getByRole('button', { name: 'Reset demo' }).click();
  await openSaves(page);
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  await expect(versions(page).nth(1)).not.toContainText('Pinned');
  await expect(detail(page)).not.toContainText('Before the Elite Four');
});

test('associates an unmatched save with a library ROM after a review', async ({ page }) => {
  await openSaves(page);
  const filter = await showFilters(page);
  await filter.getByLabel('ROM match').selectOption({ label: 'Unmatched' });
  await expect(gamesList(page).locator('.saves-game-row')).toHaveCount(1);
  await openLine(page, 'Riley', KART, 'TrimUI Brick - Loaner');
  await expect(detail(page)).toContainText('No verified ROM matches this save');
  await detail(page).getByRole('button', { name: 'Associate ROM…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Associate a library ROM' });
  await dialog.getByLabel('Search library ROMs').fill('Mario Kart');
  await dialog.getByRole('listbox', { name: 'Library ROM' }).selectOption({ label: 'Mario Kart - Super Circuit (USA).gba' });
  await dialog.getByRole('button', { name: 'Review' }).click();
  await expect(dialog).toContainText('will be shown as Mario Kart - Super Circuit (USA)');
  await expect(dialog).toContainText('The detected name and every stored version stay as they are');
  await dialog.getByRole('button', { name: 'Associate', exact: true }).click();
  await expect(dialog).toBeHidden();
  // It is no longer unmatched, so the Unmatched filter hides it.
  await expect(page.getByRole('status').filter({ hasText: 'It no longer matches the current filters.' })).toBeVisible();
  await expect(gamesList(page)).toContainText('No games match these filters.');

  await page.getByRole('button', { name: 'Clear filters' }).click();
  await openGame(page, 'Mario Kart - Super Circuit (USA)');
  await expect(detail(page).locator('.saves-versions-head')).toContainText('Associated');
  await expect(detail(page)).toContainText(KART);
  await detail(page).getByRole('button', { name: 'Clear association' }).click();
  await expect(page.locator('#save-detail-title')).toHaveText(KART);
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
  const remove = detail(page).getByRole('button', { name: 'Remove from history…' });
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
  // The same history stays selected.
  await expect(versions(page)).toHaveCount(3);
  await expect(versions(page).first()).toContainText('Latest');
  await expect(detail(page)).toContainText('1 earlier version was removed from this history.');
  await expect(histories(page, 'Alex').locator('.save-line-row[aria-current="true"]')).toContainText('3 versions');
  await expect(page.getByRole('status').filter({ hasText: 'Stored copies stay in the library' })).toBeVisible();
});

test('opens a card\'s history from SD Cards', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Retroid Pocket - Archive/ }).click();
  await page.locator('section[aria-labelledby="card-backups-title"]').getByRole('button', { name: 'View in Saves' }).click();
  await expect(page.getByRole('navigation', { name: 'Workspace' }).getByRole('button', { name: 'Saves', exact: true })).toHaveAttribute('aria-current', 'page');
  // The card filter is shown open, with an active-filter count.
  const filter = page.getByRole('group', { name: 'Filter saves' });
  await expect(filter).toBeVisible();
  await expect(filter.getByLabel('Card')).toHaveValue(RETROID_ID);
  await expect(page.getByRole('button', { name: /^Filters/ })).toContainText('1 active');
  await expect(page.locator('#saves-panel-browse .saves-filter-summary')).toContainText('4 games · 4 histories (of 13)');
  await expect(gamesList(page).locator('.saves-game-row', { hasText: 'Missing on card' })).toHaveCount(1);
  // Grandpa Lou is archived; his history stays browsable.
  await openGame(page, 'Golf (World)');
  await expect(detail(page).locator('.saves-history-gamer')).toContainText('Archived');
  await expect(detail(page)).toContainText('Grandpa Lou is archived. Their history is kept');
});

test('supports the keyboard for tabs and lists', async ({ page }) => {
  await openSaves(page);
  const browse = page.getByRole('tab', { name: 'Browse saves' });
  await browse.focus();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('tab', { name: 'Activity' })).toBeFocused();
  await expect(page.getByRole('list', { name: 'Activity', exact: true })).toBeVisible();
  await page.keyboard.press('Home');
  await expect(browse).toBeFocused();

  const rows = gamesList(page).locator('.saves-game-row');
  await rows.first().focus();
  await page.keyboard.press('ArrowDown');
  await expect(rows.nth(1)).toBeFocused();
  await page.keyboard.press('End');
  await expect(rows.last()).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(rows.last()).toHaveAttribute('aria-current', 'true');
});

test('fits a narrow window without horizontal scrolling', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 860 });
  await openSaves(page);
  await expect(gamerSwitcher(page)).toBeVisible();
  await showFilters(page);
  await openLine(page, 'Alex', GOLD, OLD_MIYOO);
  await expect(versions(page).first().getByRole('button', { name: 'Restore…' })).toBeVisible();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(1);
  const panel = page.locator('.saves-panel');
  expect(await panel.evaluate(element => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
  expect(await gamerSwitcher(page).evaluate(element => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
  await openActivity(page);
  await expect(activity(page).first()).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
});
