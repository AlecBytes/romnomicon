import type { Page } from '@playwright/test';
import { expect, nav, openDemo } from './fixtures';

/** Shared navigation for the Saves page: game list, gamer switcher, history selector and Activity. */
export async function openSaves(page: Page) {
  await openDemo(page);
  await nav(page, 'Saves');
  await expect(page.getByRole('heading', { name: 'Saves', exact: true })).toBeVisible();
}

export const gamesList = (page: Page) => page.getByRole('list', { name: 'Games', exact: true });
export const gameRow = (page: Page, title: string) => gamesList(page).locator('.saves-game-row').filter({ hasText: title });
export const gamerSwitcher = (page: Page) => page.getByRole('group', { name: 'Gamer', exact: true });
export const histories = (page: Page, gamer: string) => page.getByRole('list', { name: `Histories of ${gamer}`, exact: true });
export const versions = (page: Page) => page.getByRole('list', { name: 'Versions', exact: true }).getByRole('listitem');
export const activity = (page: Page) => page.getByRole('list', { name: 'Activity', exact: true }).getByRole('listitem');
export const detail = (page: Page) => page.locator('#save-detail');

export async function chooseGamer(page: Page, name: string) {
  const chip = gamerSwitcher(page).getByRole('button', { name: new RegExp(`^${name}`) });
  await chip.click();
  await expect(chip).toHaveAttribute('aria-pressed', 'true');
}

export async function openGame(page: Page, title: string) {
  await gameRow(page, title).click();
  await expect(page.locator('#save-detail-title')).toHaveText(title);
}

/** Opens a game, then one gamer's history of it from one card, of one kind. */
export async function openLine(page: Page, gamer: string, title: string, card: string, kind = 'Save ·') {
  await openGame(page, title);
  const row = histories(page, gamer).locator('.save-line-row', { hasText: card }).filter({ hasText: kind });
  await row.click();
  await expect(row).toHaveAttribute('aria-current', 'true');
  await expect(page.locator('#save-versions-title')).toBeVisible();
}

export async function showFilters(page: Page) {
  const toggle = page.getByRole('button', { name: /^Filters/ });
  if (await toggle.getAttribute('aria-expanded') !== 'true') await toggle.click();
  return page.getByRole('group', { name: 'Filter saves' });
}

export async function openActivity(page: Page) {
  await page.getByRole('tab', { name: 'Activity' }).click();
  await expect(page.getByRole('tab', { name: 'Activity' })).toHaveAttribute('aria-selected', 'true');
}
