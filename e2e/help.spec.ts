import { enableMinui, expect, idle, nav, openDemo, test } from './fixtures';

test('contextual help and page shortcuts round-trip through the workspace', async ({ page }) => {
  await openDemo(page);
  await enableMinui(page);
  const readyButtons: Record<string, string> = {
    Setup: 'Refresh status', Library: 'Verify files', 'SD Cards': 'Refresh', Saves: 'Refresh', MinUI: 'Refresh', Settings: 'Check stored saves',
  };
  async function expectPage(name: string) {
    await expect(page.locator('nav [aria-current]')).toHaveText(name);
    const ready = readyButtons[name];
    if (ready) await expect(page.getByRole('main').getByRole('button', { name: ready, exact: true })).toBeEnabled();
    await idle(page);
  }
  for (const name of ['Setup', 'Library', 'SD Cards', 'Saves', 'Compare', 'ROM Lists', 'Art', 'BIOS', 'MinUI', 'Settings']) {
    await nav(page, name);
    await expectPage(name);
    await nav(page, 'Help for ' + name);
    await expect(page.getByRole('heading', { level: 1, name, exact: true })).toBeFocused();
    await page.getByRole('button', { name: 'Open ' + name, exact: true }).click();
    await expectPage(name);
    await expect(page.getByRole('dialog')).toHaveCount(0);
  }
});

test('navigation filters only the menu and preserves hidden page shortcuts', async ({ page }) => {
  await openDemo(page);
  const menu = page.getByRole('navigation', { name: 'Workspace' });
  const entry = (name: string) => menu.getByRole('button', { name, exact: true });
  await expect(entry('MinUI')).toHaveCount(0);
  await nav(page, 'Settings');
  await expect(page.getByRole('button', { name: 'Check stored saves' })).toBeEnabled();
  await idle(page);
  const section = page.getByRole('region', { name: 'Navigation' });
  const choices = section.getByRole('checkbox');
  await expect(choices).toHaveCount(9);
  await expect(section.getByRole('checkbox', { name: /Settings|Help/ })).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 760 });
  for (const name of ['MinUI', 'Library']) {
    const option = section.getByRole('checkbox', { name, exact: true });
    await expect(option).toBeEnabled();
    await option.press('Space');
    await idle(page);
    await expect(option).toBeFocused();
    await expect(option).toBeChecked({ checked: name === 'MinUI' });
  }
  await expect(entry('MinUI')).toBeVisible();
  await expect(entry('Library')).toHaveCount(0);
  expect(await section.evaluate(el => el.scrollWidth)).toBeLessThanOrEqual(await section.evaluate(el => el.clientWidth));
  await page.reload();
  await expect(page.getByText('368 ROMs in 12 systems')).toBeVisible();
  await expect(entry('Library')).toHaveCount(0);
  await expect(entry('MinUI')).toBeVisible();
  await nav(page, 'Help for Library');
  await page.getByRole('button', { name: 'Open Library', exact: true }).click();
  await expect(page.getByText('368 ROMs in 12 systems')).toBeVisible();
  await nav(page, 'Settings');
  await page.getByRole('radio', { name: 'Matrix' }).click();
  await idle(page);
  await section.getByRole('button', { name: 'Restore defaults' }).click();
  await idle(page);
  await expect(entry('Library')).toBeVisible();
  await expect(entry('MinUI')).toHaveCount(0);
  await expect(page.getByRole('radio', { name: 'Matrix' })).toBeChecked();
  await expect(entry('Help')).toBeEnabled();
});

test('stale and protected IDs cannot remove Settings or Help', async ({ page }) => {
  await openDemo(page);
  await page.evaluate(() => localStorage.setItem('romnomicon.demo.hiddenPages',
    JSON.stringify(['obsolete', 'settings', 'help', 'bios'])));
  await page.reload();
  await expect(page.getByText('368 ROMs in 12 systems')).toBeVisible();
  await nav(page, 'Settings');
  await expect(page.getByRole('button', { name: 'Check stored saves' })).toBeEnabled();
  await idle(page);
  await expect(page.getByRole('checkbox', { name: 'BIOS', exact: true })).not.toBeChecked();
  await nav(page, 'Help');
  await expect(page.locator('article')).toBeVisible();
});

test('contextual help respects the unsaved list prompt', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'ROM Lists');
  await page.locator('#name').fill('Unfinished list');
  await nav(page, 'Help for ROM Lists');
  await page.getByRole('button', { name: 'Keep editing' }).click();
  await expect(page.locator('#name')).toHaveValue('Unfinished list');
  await nav(page, 'Help for ROM Lists');
  await page.getByRole('button', { name: 'Discard edits' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'ROM Lists' })).toBeFocused();
});

test('offline search opens a matching guide and supports keyboard toggles and reset', async ({ page }) => {
  await openDemo(page);
  await nav(page, 'Settings');
  await page.waitForLoadState('networkidle');
  await page.context().setOffline(true);
  await nav(page, 'Help');
  await expect(page.getByRole('heading', { name: 'Getting Started' })).toBeVisible();
  const first = page.getByRole('button', { name: 'Set up your first card' });
  await expect(first).toHaveAttribute('aria-expanded', 'true');
  await first.press('Space');
  await expect(page.locator('article ol')).toBeHidden();
  await first.press('Enter');
  await expect(page.locator('article ol')).toBeVisible();
  const search = page.getByRole('searchbox', { name: 'Search help' });
  await search.fill('CONFIRM FRESH INDEX');
  await page.locator('aside').getByRole('button', { name: 'Recover the index from files' }).click();
  const guide = page.locator('article').getByRole('button', { name: 'Recover the index from files' });
  await expect(guide).toBeFocused();
  await expect(guide).toHaveAttribute('aria-expanded', 'true');
  await expect(page.locator('article ol:visible')).toContainText('Confirm fresh index');
  await search.fill('nonexistenttopic');
  await expect(page.getByText(/No matching topics/)).toBeVisible();
  await page.getByRole('button', { name: 'Clear search' }).click();
  await page.getByRole('button', { name: 'Troubleshooting' }).click();
  await nav(page, 'Help');
  await expect(first).toBeVisible();
});

test('Help fits theme and menu choices at desktop and narrow widths', async ({ page }) => {
  await openDemo(page);
  const themes = ['Retro Vibes', 'Retro Emo', 'Dark Mode', 'Nintendo Purple', 'Matrix'];
  for (const [i, theme] of themes.entries()) {
    await nav(page, 'Settings');
    const position = ['Left', 'Right', 'Top'][i % 3];
    for (const name of [theme, position]) {
      await page.getByRole('radio', { name, exact: true }).check();
      await idle(page);
    }
    await nav(page, 'Help');
    await expect(page.locator('.app-shell')).toHaveAttribute('data-theme', theme.toLowerCase().replace(' ', '-'));
    for (const width of [1050, 760, 390]) {
      await page.setViewportSize({ width, height: 760 });
      await expect(page.locator('article')).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    }
    await page.setViewportSize({ width: 1050, height: 760 });
  }
});
