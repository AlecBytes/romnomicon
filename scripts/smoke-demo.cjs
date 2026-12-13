// Public-path smoke test. Uses the browser and network as a visitor would.
const assert = require('node:assert/strict');
const { chromium } = require('playwright');
const { createHash } = require('node:crypto');
const [revision, ...urls] = process.argv.slice(2);
assert.match(revision, /^[a-f0-9]{40}$/);
assert.ok(urls.length);

async function smoke(browser, url) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 960 } });
  const problems = [];
  page.on('pageerror', err => problems.push(err.message));
  page.on('response', r => { if (r.status() >= 400) problems.push(r.status() + ' ' + r.url()); });
  page.on('request', r => {
    if (/^https?:/.test(r.url()) && new URL(r.url()).origin !== new URL(url).origin) problems.push('Off-site request');
  });
  await page.goto(url);
  const notice = page.getByRole('complementary', {name:'Demo notice'});
  const link = async name => {
    const el = notice.getByRole('link', {name});
    await el.waitFor();
    const response = await page.request.get(await el.evaluate(a => a.href));
    assert.equal(response.status(), 200);
    return response.body();
  };
  const source = await link('Source');
  const licenses = (await link('Licenses')).toString();
  assert.equal(source.subarray(0, 2).toString(), 'PK');
  assert.equal(source.subarray(-40).toString(), revision);
  const digest = createHash('sha256').update(source).digest('hex');
  for (const term of [revision, digest, 'GNU GENERAL PUBLIC LICENSE', 'SIL OPEN FONT LICENSE', 'B.C.Rikko', 'Angular', 'rxjs']) {
    assert.ok(licenses.toLowerCase().includes(term.toLowerCase()), 'Missing ' + term);
  }
  const library = () => page.getByText('368 ROMs in 12 systems').waitFor();
  await library();
  await page.waitForFunction(() => [...document.images].some(img => img.src.includes('system-logos/') && img.naturalWidth === 104)
    && [...document.images].some(img => img.src.startsWith('blob:') && img.naturalWidth > 0));
  for (const name of ['Setup', 'SD Cards', 'Saves', 'Compare', 'ROM Lists', 'Art', 'BIOS', 'MinUI', 'Settings', 'Library']) {
    const button = page.getByRole('navigation', {name:'Workspace'}).getByRole('button', { name, exact:true });
    await page.waitForFunction(() => !document.querySelector('nav button:disabled'));
    await button.click();
    await page.getByRole('navigation', {name:'Workspace'}).getByRole('button', {name, exact:true})
      .and(page.locator('[aria-current="page"]')).waitFor({ timeout: 6000 }).catch(async err => {
        console.error('Active workspace', await page.locator('nav button[aria-current]').allTextContents(),
          await page.getByRole('dialog').allTextContents(), problems);
        throw err;
      });
    await page.waitForTimeout(300);
  }
  await page.getByRole('complementary', {name:'Systems'}).getByRole('button', {name:/^Game Boy Advance/}).click();
  await page.getByRole('searchbox', {name:'Search this system'}).fill('Cloudforge');
  await page.waitForFunction(() => document.querySelectorAll('table.library-table tbody tr').length === 3);
  await page.locator('table.library-table tbody tr').first().click();
  await page.getByRole('complementary', {name:'ROM details'}).getByText(/Cloudforge/).first().waitFor();
  await Promise.all([page.waitForEvent('load'), notice.getByRole('button', {name:'Reset demo'}).click()]);
  await library();
  assert.deepEqual(problems, []);
  console.log(url, 'navigation, artwork, search, details, reset, source and licenses OK', digest);
  await page.close();
}

(async () => {
  const browser = await chromium.launch();
  try { for (const url of urls) await smoke(browser, url); }
  finally { await browser.close(); }
})().catch(err => { console.error(err); process.exitCode = 1; });
