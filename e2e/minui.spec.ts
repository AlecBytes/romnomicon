import { expect, nav, openDemo, test } from './fixtures';

test('sets up a MinUI card from the kit, reviewing each step before it writes', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'MinUI');
  await expect(page.getByLabel('SD card')).toHaveValue('6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01');
  await expect(page.getByLabel('Device')).toHaveValue('miyoo-mini-plus');
  await expect(page.getByRole('button', { name: 'Review install…' })).toBeDisabled();

  await page.getByRole('button', { name: 'Import MinUI folder…' }).click();
  await expect(page.locator('.minui-summary')).toContainText('MinUI release MinUI-20251127-1');
  await expect(page.locator('.minui-kit')).toContainText('MinUI-20251127-1');

  await page.getByRole('button', { name: 'Add images…' }).click();
  const logos = page.getByRole('list', { name: 'Boot logos' });
  await expect(logos.locator('.minui-logo-name')).toHaveText(['logo_star', 'logo_photo']);
  await page.getByLabel('Device').selectOption('miyoo-mini-flip');
  await expect(logos.locator('li').nth(1)).toContainText('Too detailed');
  await page.getByLabel('Device').selectOption('miyoo-mini-plus');

  await page.getByRole('button', { name: 'Review install…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Install or repair MinUI' });
  await expect(dialog).toContainText('MinUI.zip');
  await expect(dialog).toContainText('Tools/miyoomini/Files.pak.disabled');
  await dialog.getByRole('button', { name: 'Install', exact: true }).click();
  await expect(dialog.getByRole('status')).toContainText('Done:');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();

  // A second review finds everything in place and offers nothing to apply.
  await page.getByRole('button', { name: 'Review install…' }).click();
  await expect(dialog).toContainText('0 to add');
  await expect(dialog.getByRole('button', { name: 'Install', exact: true })).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Cancel' }).click();

  await page.getByRole('button', { name: 'Review boot logo…' }).click();
  const logoDialog = page.getByRole('dialog', { name: 'Set boot logo' });
  await expect(logoDialog).toContainText('Bootlogo.pak.disabled → Bootlogo.pak');
  await logoDialog.getByRole('button', { name: 'Set boot logo' }).click();
  await expect(logoDialog.getByRole('status')).toContainText('Done:');
  await logoDialog.getByRole('button', { name: 'Close' }).click();

  await page.getByRole('button', { name: 'Review shortcuts…' }).click();
  const shortcuts = page.getByRole('dialog', { name: 'Set fast-forward shortcuts' });
  await expect(shortcuts).toContainText('.userdata/miyoomini/GBA-gpsp/minarch.cfg');
  await shortcuts.getByRole('button', { name: 'Cancel' }).click();
});
