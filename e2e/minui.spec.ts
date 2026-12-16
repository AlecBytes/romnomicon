import { enableMinui, expect, nav, openDemo, test } from './fixtures';

test('keeps the selected boot logo when reopening MinUI', async ({ page }) => {
  await openDemo(page);
  await enableMinui(page);
  await nav(page, 'MinUI');
  await page.getByRole('button', { name: 'Add images…' }).click();
  const choices = page.getByRole('list', { name: 'Boot logos' }).getByRole('radio');
  await expect(choices.first()).toBeChecked();
  await choices.nth(1).check();
  await expect(page.locator('#minui-logos-title + .minui-status')).toContainText('logo_photo');
  await nav(page, 'Library');
  await expect(page.getByText('368 ROMs in 12 systems')).toBeVisible();
  await nav(page, 'MinUI');
  await expect(choices.nth(1)).toBeChecked();
});

test('sets up a MinUI card from the kit, reviewing each step before it writes', async ({ page }) => {
  await openDemo(page);
  await enableMinui(page);
  await nav(page, 'MinUI');
  // The rail shows what is still needed: the card is chosen, the release is not.
  await expect(page.locator('#minui-kit-status')).toHaveText('Needed: Import a MinUI release');
  await expect(page.locator('#minui-card-status')).toContainText('Done:');
  await expect(page.locator('#minui-setup-status')).toHaveText('Not ready: Waiting for a release');
  await expect(page.getByLabel('SD card')).toHaveValue('6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01');
  await expect(page.getByLabel('Device')).toHaveValue('miyoo-mini-plus');
  await expect(page.getByRole('button', { name: 'Review install…' })).toBeDisabled();

  await page.getByRole('button', { name: 'Import MinUI folder…' }).click();
  await expect(page.locator('.minui-summary')).toContainText('MinUI release MinUI-20251127-1');
  await expect(page.getByLabel('Release to install')).toHaveValue('MinUI-20251127-1');
  await expect(page.locator('#minui-kit-status')).toHaveText('Done: MinUI-20251127-1');
  await expect(page.locator('#minui-setup-status')).toHaveText('Ready: Ready to review');
  await expect(page.locator('.minui-step.needed')).toHaveCount(0);

  // A new release becomes the default; the older one can be chosen again.
  await page.getByRole('button', { name: 'Import new release…' }).click();
  await expect(page.getByLabel('Release to install')).toHaveValue('MinUI-20260301-1');
  await page.getByLabel('Release to install').selectOption('MinUI-20251127-1');
  await expect(page.getByText('MinUI-20251127-1 is now the release card setup uses.')).toBeVisible();

  await page.getByRole('button', { name: 'Add images…' }).click();
  const logos = page.getByRole('list', { name: 'Boot logos' });
  await expect(logos.locator('.minui-logo-name')).toHaveText(['logo_star', 'logo_photo']);
  // Thumbnails are blob URLs (the desktop app's content policy blocks data: images) and actually load.
  const thumbnail = logos.locator('img').first();
  await expect(thumbnail).toHaveAttribute('src', /^blob:/);
  await expect.poll(() => thumbnail.evaluate(image => (image as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);
  // Flip turns a logo stored upside down; the preview changes and the button shows it is on.
  const before = await thumbnail.getAttribute('src');
  await page.getByRole('button', { name: 'Flip logo_star' }).click();
  await expect(page.getByRole('button', { name: 'Flip logo_star' })).toHaveAttribute('aria-pressed', 'true');
  await expect(thumbnail).not.toHaveAttribute('src', before!);

  // Images start from the imported and built-in ones; a chosen image can be flipped or reset.
  const menu = page.getByRole('list', { name: 'Menu' });
  await expect(menu.locator('li').first()).toContainText('From your MinUI folder');
  await expect(menu.locator('li').nth(1)).toContainText('Built in');
  const systems = page.getByRole('list', { name: 'ROM folders' });
  await expect(systems.locator('li')).toHaveCount(10);
  await expect(systems.locator('li').last()).toContainText('Sega CD');
  await expect(systems.locator('img').first()).toHaveAttribute('src', /^blob:/);
  await expect(page.getByRole('button', { name: 'Review customizations…' })).toBeDisabled();
  await page.getByRole('button', { name: 'Choose image for Recently Played.png' }).click();
  await expect(menu.locator('li').nth(1)).toContainText('Your image: Recently Played.png');
  await page.getByRole('button', { name: 'Flip Recently Played.png' }).click();
  await expect(page.getByRole('button', { name: 'Flip Recently Played.png' })).toHaveAttribute('aria-pressed', 'true');

  // Map files: built-in ones can be saved; any folder can get an uploaded one.
  const maps = page.locator('.minui-maps');
  await expect(maps.getByRole('row', { name: /^NES/ })).toContainText('Built in');
  await expect(page.getByRole('button', { name: 'Save a copy of the Game Boy map.txt' })).toBeDisabled();
  await page.getByRole('button', { name: 'File format' }).click();
  const format = page.getByRole('dialog', { name: 'The map.txt file format' });
  await expect(format).toContainText('one tab character');
  await format.getByRole('button', { name: 'Close' }).click();
  await expect(format).toBeHidden();
  await page.getByRole('button', { name: 'Save a copy of the NES map.txt' }).click();
  const saved = page.getByRole('dialog', { name: 'map.txt saved' });
  await expect(saved).toContainText('The file was saved to C:\\Demo\\Saved maps\\NES map.txt.');
  // The browser demo cannot open File Explorer and says so.
  await saved.getByRole('button', { name: 'Open containing folder' }).click();
  await expect(saved.getByRole('alert')).toContainText('not available in the web demo');
  await saved.getByRole('button', { name: 'Close' }).click();
  await expect(saved).toBeHidden();
  // Saving again would overwrite the file; the refusal is a popup, not a line at the top of the page.
  await page.getByRole('button', { name: 'Save a copy of the NES map.txt' }).click();
  const failure = page.getByRole('dialog', { name: 'That did not work' });
  await expect(failure).toContainText('Saving the NES map.txt');
  await expect(failure.getByRole('alert')).toContainText('already exists');
  await failure.getByRole('button', { name: 'OK' }).click();
  await expect(failure).toBeHidden();
  await page.getByRole('button', { name: 'Upload a map.txt for Game Boy', exact: true }).click();
  await expect(maps.getByRole('row', { name: /^Game Boy 01\)/ })).toContainText('Your file: Game Boy map.txt');

  // The Extra tools step is hidden for now.
  await expect(page.getByRole('heading', { name: 'Extra tools' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Add tool…' })).toHaveCount(0);
  await expect(page.locator('#minui-setup-progress-label')).toContainText('0 of 5');

  await page.getByRole('button', { name: 'Review install…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Install or repair MinUI' });
  await expect(dialog).toContainText('MinUI.zip');
  await expect(dialog).toContainText('Tools/miyoomini/Files.pak.disabled');
  await expect(dialog).toContainText('Roms/01) Game Boy (GB)/map.txt');
  await expect(dialog).not.toContainText('MinPoke');
  await dialog.getByRole('button', { name: 'Install', exact: true }).click();
  await expect(dialog.getByRole('status')).toContainText('Done:');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();
  // After an install the page walks through the first boot; Later leaves it for now.
  const firstBoot = page.getByRole('dialog', { name: 'Finish the install on the Miyoo Mini Plus' });
  await expect(firstBoot).toContainText('Wait until MinUI has finished installing');
  await firstBoot.getByRole('button', { name: 'Later' }).click();
  await expect(firstBoot).toBeHidden();
  // The section keeps its own progress: install is checked off with its result.
  await expect(page.locator('#minui-setup-progress-label')).toContainText('1 of 5');
  await expect(page.locator('.minui-steps > li.done')).toContainText('Done:');
  await expect(page.locator('#minui-setup-status')).toHaveText('Ready: 1 of 5 steps done on this card');

  // A second review finds everything in place and offers nothing to apply.
  await page.getByRole('button', { name: 'Review install…' }).click();
  await expect(dialog).toContainText('0 to add');
  await expect(dialog.getByRole('button', { name: 'Install', exact: true })).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Cancel' }).click();

  await page.getByRole('button', { name: 'Review boot logo…' }).click();
  const logoDialog = page.getByRole('dialog', { name: 'Set boot logo' });
  await expect(logoDialog).toContainText('Bootlogo.pak.disabled → Bootlogo.pak');
  await expect(logoDialog).toContainText('Firmware version check commented out');
  await logoDialog.getByRole('button', { name: 'Set boot logo' }).click();
  await expect(logoDialog.getByRole('status')).toContainText('Done:');
  await logoDialog.getByRole('button', { name: 'Close' }).click();

  // Install already used the owner's image and map.txt, so the customizations step has nothing new to do.
  await page.getByRole('button', { name: 'Review customizations…' }).click();
  const customDialog = page.getByRole('dialog', { name: 'Update your customizations' });
  await expect(customDialog).toContainText('0 to add · 0 to replace · 0 to rename · 2 already there');
  await customDialog.getByRole('button', { name: 'Cancel' }).click();
  // A step with nothing to change counts as done too.
  await expect(page.locator('#minui-setup-progress-label')).toContainText('3 of 5');
  await expect(page.locator('.minui-steps > li.done').filter({ hasText: 'Your customizations' })).toContainText('Already up to date.');
  await page.getByRole('button', { name: 'Reset Recently Played.png to the default' }).click();
  await expect(menu.locator('li').nth(1)).toContainText('Built in');

  await page.getByRole('button', { name: 'Review shortcuts…' }).click();
  const shortcuts = page.getByRole('dialog', { name: 'Set fast-forward shortcuts' });
  await expect(shortcuts).toContainText('.userdata/miyoomini/GBA-gpsp/minarch.cfg');
  await shortcuts.getByRole('button', { name: 'Cancel' }).click();
});

test('reuses saved menu images', async ({ page }) => {
  await openDemo(page);
  await enableMinui(page);
  await nav(page, 'MinUI');
  await expect(page.getByRole('button', { name: 'Choose a saved image for Collections.png' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Choose image for Recently Played.png' }).click();
  const menu = page.getByRole('list', { name: 'Menu' });
  await expect(menu.locator('li').nth(1)).toContainText('Your image: Recently Played.png');
  // The image chosen for Recently Played can be used for Collections too.
  await page.getByRole('button', { name: 'Choose a saved image for Collections.png' }).click();
  const picker = page.getByRole('dialog', { name: 'Saved images for Collections.png' });
  await expect(picker.locator('img').first()).toHaveAttribute('src', /^blob:/);
  await picker.getByRole('button', { name: 'Use Recently Played.png' }).click();
  await expect(picker).toBeHidden();
  await expect(menu.locator('li').first()).toContainText('Your image: Recently Played.png');
  await page.getByRole('button', { name: 'Choose a saved image for Collections.png' }).click();
  await picker.getByRole('button', { name: 'Remove saved Recently Played.png' }).click();
  await expect(picker).toContainText('No saved images left.');
  await picker.getByRole('button', { name: 'Close' }).click();
  await expect(menu.locator('li').first()).toContainText('Your image: Recently Played.png');
});

test('after an install, guides the first boot and then opens Compare with the card', async ({ page }) => {
  await openDemo(page);
  await enableMinui(page);
  await nav(page, 'MinUI');
  await page.getByRole('button', { name: 'Import MinUI folder…' }).click();
  await page.getByRole('button', { name: 'Review install…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Install or repair MinUI' });
  await dialog.getByRole('button', { name: 'Install', exact: true }).click();
  await expect(dialog.getByRole('status')).toContainText('Done:');
  await dialog.getByRole('button', { name: 'Close' }).click();
  const firstBoot = page.getByRole('dialog', { name: 'Finish the install on the Miyoo Mini Plus' });
  await expect(firstBoot).toBeVisible();
  // The demo card stays connected (it cannot really be ejected and reinserted), so Continue opens Compare.
  await firstBoot.getByRole('button', { name: 'Continue' }).click();
  await expect(firstBoot).toBeHidden();
  await expect(page.locator('#compare-heading')).toBeVisible();
});

test('a card ejected for its first boot must be back before Continue', async ({ page }) => {
  await openDemo(page);
  await enableMinui(page);
  await nav(page, 'MinUI');
  await page.getByRole('button', { name: 'Import MinUI folder…' }).click();
  await page.getByRole('button', { name: 'Review install…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Install or repair MinUI' });
  await dialog.getByRole('button', { name: 'Install', exact: true }).click();
  await expect(dialog.getByRole('status')).toContainText('Done:');
  await dialog.getByRole('button', { name: 'Close' }).click();
  const firstBoot = page.getByRole('dialog', { name: 'Finish the install on the Miyoo Mini Plus' });
  await firstBoot.getByRole('button', { name: 'Eject card' }).click();
  await expect(firstBoot.getByRole('status')).toHaveText('Safe to remove.');
  await firstBoot.getByRole('button', { name: 'Continue' }).click();
  await expect(firstBoot.getByRole('alert')).toContainText('back into this PC first');
  await expect(firstBoot).toBeVisible();
});
