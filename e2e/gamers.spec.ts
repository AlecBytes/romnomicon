import { expect, nav, openDemo, test } from './fixtures';

test('manages gamer profiles in Settings without deleting anyone', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'Settings');
  const section = page.locator('gamer-settings');
  const gamers = section.getByRole('list', { name: 'Gamers', exact: true });
  await expect(gamers.locator('.gamer-name')).toHaveText(['Alex', 'Riley', 'Sam']);
  await expect(section.getByText('Archived gamers (1)')).toBeVisible();

  const add = section.getByRole('form', { name: 'Add a gamer' });
  await add.getByLabel('Name').fill('Jordan');
  await add.getByLabel('Avatar').fill('🐢');
  await add.getByRole('button', { name: 'Add gamer' }).click();
  await expect(section.getByRole('status').filter({ hasText: 'Jordan was added.' })).toBeVisible();
  await expect(gamers.locator('.gamer-name')).toHaveText(['Alex', 'Riley', 'Sam', 'Jordan']);

  // Duplicate names, including archived gamers, are refused.
  await add.getByLabel('Name').fill('grandpa lou');
  await add.getByRole('button', { name: 'Add gamer' }).click();
  await expect(section.getByRole('alert')).toContainText('archived gamer is already named');

  await gamers.getByRole('button', { name: 'Edit Jordan' }).click();
  const edit = section.getByRole('form', { name: 'Edit Jordan' });
  await edit.getByLabel('Name').fill('Jordan B');
  await edit.getByRole('button', { name: 'Save gamer' }).click();
  await expect(gamers.locator('.gamer-name')).toContainText(['Jordan B']);

  await gamers.getByRole('button', { name: 'Archive Jordan B' }).click();
  const dialog = page.getByRole('dialog', { name: 'Archive Jordan B?' });
  await expect(dialog).toContainText('every save stay in the library');
  await dialog.getByRole('button', { name: 'Archive gamer' }).click();
  await expect(gamers.locator('.gamer-name')).toHaveText(['Alex', 'Riley', 'Sam']);
  await section.getByText('Archived gamers (2)').click();
  const archived = section.getByRole('list', { name: 'Archived gamers' });
  await archived.getByRole('button', { name: 'Restore Grandpa Lou' }).click();
  await expect(gamers.locator('.gamer-name')).toHaveText(['Alex', 'Riley', 'Sam', 'Grandpa Lou']);
});

test('assigns gamers to registered cards, including disconnected ones', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');

  await page.getByRole('button', { name: /^Miyoo Mini Plus - Main/ }).click();
  const gamer = page.locator('section[aria-labelledby="card-gamer-title"]');
  await expect(gamer.locator('.card-gamer-current')).toContainText('Riley');
  const select = gamer.getByLabel('Gamer for Miyoo Mini Plus - Main');
  const auto = gamer.getByLabel('Allow automatic backups');
  await expect(auto).not.toBeChecked();
  await auto.check();
  await expect(page.getByRole('status').filter({ hasText: 'Automatic backups are allowed for Riley' })).toBeVisible();

  // Reassigning turns automatic backups off until they are confirmed again.
  await select.selectOption({ label: 'Sam' });
  await expect(page.getByRole('status').filter({ hasText: 'Automatic backups were turned off' })).toBeVisible();
  await expect(gamer.locator('.card-gamer-current')).toContainText('Sam');
  await expect(auto).not.toBeChecked();

  // A shared card is manual only.
  await page.getByRole('button', { name: /^RG35XX Plus/ }).click();
  await expect(gamer.locator('.card-gamer-current')).toContainText('Shared');
  await expect(gamer.getByLabel('Allow automatic backups')).toBeDisabled();

  // The disconnected card keeps its assignment and shows the archived gamer clearly.
  await page.getByRole('button', { name: /^Retroid Pocket - Archive/ }).click();
  await expect(page.locator('#card-workspace .badge').first()).toHaveText('Disconnected');
  await expect(gamer.locator('.card-gamer-current')).toContainText('Grandpa Lou');
  await expect(gamer.getByText('Grandpa Lou is archived.')).toBeVisible();
  await gamer.getByLabel('Gamer for Retroid Pocket - Archive').selectOption({ label: 'Sam' });
  await expect(gamer.locator('.card-gamer-current')).toContainText('Sam');

  // An unregistered card has no assignment until it is registered.
  await page.getByRole('button', { name: /^SD Card \(H:\)/ }).click();
  await expect(gamer).toContainText('Register the card to assign a gamer.');

  await page.getByRole('button', { name: 'Reset demo' }).click();
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^Miyoo Mini Plus - Main/ }).click();
  await expect(page.locator('section[aria-labelledby="card-gamer-title"] .card-gamer-current')).toContainText('Riley');
});

test('registering a card can assign a gamer, and never restores one by itself', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'SD Cards');
  await page.getByRole('button', { name: /^SD Card \(H:\)/ }).click();
  await page.getByRole('group', { name: 'Card actions' }).getByRole('button', { name: 'Register' }).click();
  const dialog = page.getByRole('dialog', { name: 'Register this card' });
  await dialog.getByRole('button', { name: 'Manual Registration' }).click();
  await dialog.getByLabel('Card name').fill('Brick - Allium');
  await expect(dialog.getByLabel('Gamer')).toHaveValue('');
  await dialog.getByLabel('Gamer').selectOption({ label: 'Alex' });
  await dialog.getByRole('button', { name: 'Register card' }).click();
  await expect(dialog).toBeHidden();
  await expect(page.locator('#card-workspace-title')).toHaveText('Brick - Allium');
  const gamer = page.locator('section[aria-labelledby="card-gamer-title"]');
  await expect(gamer.locator('.card-gamer-current')).toContainText('Alex');

  // Forget it, then register again: the assignment is not restored.
  await page.getByRole('group', { name: 'Card actions' }).getByRole('button', { name: /More/ }).click();
  await page.getByRole('menuitem', { name: 'Forget card…' }).click();
  await page.getByRole('dialog', { name: /^Forget/ }).getByRole('button', { name: 'Forget card' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'was removed from this PC' })).toBeVisible();
  await page.getByRole('group', { name: 'Card actions' }).getByRole('button', { name: 'Register' }).click();
  await dialog.getByRole('button', { name: 'Manual Registration' }).click();
  await expect(dialog.getByLabel('Gamer')).toHaveValue('');
  await dialog.getByRole('button', { name: 'Register card' }).click();
  await expect(dialog).toBeHidden();
  await expect(gamer.locator('.card-gamer-current')).toContainText('Unassigned');
});
