import { expect, nav, openDemo, test } from './fixtures';

test('backs up a card\'s saves for its gamer after a review, and lists the session', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Miyoo Mini Plus - Main/ }).click();
  const section = page.locator('section[aria-labelledby="card-backups-title"]');
  await expect(section).toContainText('No backups from this card yet.');

  await section.getByRole('button', { name: 'Back up saves…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Back up saves from Miyoo Mini Plus - Main' });
  await expect(dialog.getByLabel('Whose saves are these?')).toHaveValue('3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c02');
  await dialog.getByRole('button', { name: 'Find saves' }).click();

  const list = dialog.getByRole('list', { name: 'Saves found on the card' });
  await expect(list.getByRole('listitem').first()).toBeVisible();
  await expect(dialog).toContainText('For Riley');
  await expect(dialog).toContainText('the card\'s gamer');
  // Leave the save states out; companions (such as the clock file) travel with their save.
  await dialog.getByRole('checkbox', { name: /^Save states/ }).uncheck();
  await expect(list).toContainText('with Clock');
  const start = dialog.getByRole('button', { name: /^Back up \d+ saves?$/ });
  await start.click();

  await expect(dialog.getByRole('status').filter({ hasText: 'Backup complete for Riley' })).toBeVisible();
  await expect(dialog).toContainText('The card was not changed.');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();
  const history = section.getByRole('list', { name: 'Recent backups from this card' });
  await expect(history.getByRole('listitem')).toHaveCount(1);
  await expect(history).toContainText('Complete');
  await expect(history).toContainText('for Riley');

  // An identical second run records unchanged files.
  await section.getByRole('button', { name: 'Back up saves…' }).click();
  await dialog.getByRole('button', { name: 'Find saves' }).click();
  await expect(dialog).toContainText('Last backup for Riley from this card');
  await dialog.getByRole('checkbox', { name: /^Save states/ }).uncheck();
  await start.click();
  await expect(dialog.getByRole('status').filter({ hasText: 'Backup complete' })).toBeVisible();
  await expect(dialog.locator('.backup-counts')).toContainText('Unchanged');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(history.getByRole('listitem')).toHaveCount(2);
  await expect(history.getByRole('listitem').first()).toContainText('unchanged');

  await page.getByRole('button', { name: 'Reset demo' }).click();
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Miyoo Mini Plus - Main/ }).click();
  await expect(page.locator('section[aria-labelledby="card-backups-title"]')).toContainText('No backups from this card yet.');
});

test('a shared card needs a one-time gamer choice that leaves the card unassigned', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 860 });
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^RG35XX Plus/ }).click();
  const section = page.locator('section[aria-labelledby="card-backups-title"]');
  await section.getByRole('button', { name: 'Back up saves…' }).click();
  const dialog = page.getByRole('dialog', { name: /^Back up saves from/ });
  await expect(dialog).toContainText('This card is shared');
  const find = dialog.getByRole('button', { name: 'Find saves' });
  await expect(find).toBeDisabled();
  await dialog.getByLabel('Whose saves are these?').selectOption({ label: 'Alex' });
  await find.click();
  await expect(dialog).toContainText('one-time choice');
  const list = dialog.getByRole('list', { name: 'Saves found on the card' });
  await expect(list.getByRole('listitem').first()).toBeVisible();
  // The dialog fits a narrow window without horizontal scrolling.
  const overflow = await dialog.evaluate(element => element.scrollWidth - element.clientWidth);
  expect(overflow).toBeLessThanOrEqual(1);
  await dialog.getByRole('button', { name: /^Back up \d+ saves?$/ }).click();
  await expect(dialog.getByRole('status').filter({ hasText: 'Backup complete for Alex' })).toBeVisible();
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(section.getByRole('list', { name: 'Recent backups from this card' })).toContainText('one-time choice');
  await expect(page.locator('section[aria-labelledby="card-gamer-title"] .card-gamer-current')).toContainText('Shared');
});

test('a disconnected card shows its history but cannot be backed up', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Retroid Pocket - Archive/ }).click();
  const section = page.locator('section[aria-labelledby="card-backups-title"]');
  await expect(section.getByRole('button', { name: 'Back up saves…' })).toBeDisabled();
  await expect(section).toContainText('Connect the card to back up its saves.');
});
