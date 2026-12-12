// Usage: PLAYWRIGHT_MODULE=/absolute/path/to/playwright/index.mjs CHROMIUM_PATH=/usr/bin/chromium node tests/fixtures/r70/check.mjs
import assert from 'node:assert/strict';
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';

const module = process.env.PLAYWRIGHT_MODULE;
const { chromium } = module ? await import(pathToFileURL(module)) : await import('playwright');
const fixture = import.meta.url;
const server = http.createServer(async (req, res) => {
  const pathname = new URL(req.url, 'http://localhost').pathname;
  if (!['/history.html', '/history.mjs'].includes(pathname)) {
    res.writeHead(404).end();
    return;
  }
  res.setHeader('content-type', pathname.endsWith('.html') ? 'text/html; charset=utf-8' : 'text/javascript');
  res.end(await readFile(new URL('.' + pathname, fixture)));
});
await new Promise((resolve, reject) => server.listen(0, '127.0.0.1', resolve).on('error', reject));
const address = 'http://127.0.0.1:' + server.address().port + '/history.html';
async function visibleRows(page) {
  return page.locator('#recent').evaluate(list => {
    const viewport = list.getBoundingClientRect();
    return [...list.children].filter(row => {
      const position = row.getBoundingClientRect();
      return position.top >= viewport.top - 0.5 && position.bottom <= viewport.bottom + 0.5;
    }).length;
  });
}
async function readingPosition(page) {
  return page.locator('#recent').evaluate(list => {
    const row = [...list.children].find(item => item.offsetTop + item.offsetHeight > list.scrollTop);
    return [row.dataset.event, row.offsetTop - list.scrollTop];
  });
}
let browser;
try {
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, headless: true });
  for (const [width, limit] of [[1440, 15], [390, 5]]) {
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    await page.goto(address);
    await page.waitForFunction(() => Boolean(window.fixture));
    await page.evaluate(() => {
      for (let n = 1; n <= 30; n++) window.fixture.scan('P-' + n, n === 3 ? 4 : 1);
    });
    assert.equal(await visibleRows(page), limit, 'recent rows must actually be visible');
    if (width > 700) {
      await page.locator('#recent').evaluate(element => {
        element.style.maxBlockSize = '120px';
        element.scrollTop = 82;
      });
      const anchor = await readingPosition(page);
      await page.evaluate(() => window.fixture.scan('position-check'));
      assert.deepEqual(await readingPosition(page), anchor, 'preserve the same visible item and offset');
      await page.click('#undo');
      await page.locator('#recent').evaluate(element => { element.style.maxBlockSize = ''; });
    }
    await page.click('#open');
    await page.click('#close');
    assert.equal(await page.evaluate(() => document.activeElement.id), 'open', 'normal close must return focus');
    await page.click('#open');
    await page.locator('#scanner').fill('P-31');
    await page.keyboard.press('Enter');
    assert.equal(await page.evaluate(() => window.fixture.count()), 34);
    // Trigger the reader's delayed completion without moving focus in the harness.
    await page.locator('#close').evaluate(button => button.click());
    assert.equal(await page.evaluate(() => document.activeElement.id), 'scanner', 'delayed close must preserve input');
    await page.keyboard.type('P-32');
    await page.keyboard.press('Enter');
    assert.equal(await page.evaluate(() => window.fixture.count()), 35, 'next scan counted once');
    await page.click('#open');
    const full = await page.locator('#full li').allTextContents();
    assert.equal(full.length, 32);
    assert.equal(full[2], 'P-3 × 4');
    assert.equal(full.at(-1), 'P-32 × 1');
    // Reload from saved data, then verify Undo still targets the last item.
    await page.reload();
    await page.click('#undo');
    assert.equal(await page.evaluate(() => window.fixture.count()), 34);
    await page.click('#open');
    assert.equal(await page.locator('#full li').count(), 31);
    assert.equal(await page.locator('#full li').last().textContent(), 'P-31 × 1');
    await page.click('#close');
    await page.evaluate(() => { for (let n = 0; n < 1000; n++) window.fixture.scan('S-' + n); });
    const reads = await page.evaluate(() => {
      window.fixture.resetReads();
      window.fixture.scan('new');
      return window.fixture.reads();
    });
    assert.equal(reads, limit, 'per-scan reads independent of saved history length');
    console.log(`PASS ${width}px: ${limit} recent, ordinary/delayed close, exactly-once scan, saved order/quantity and Undo, ${reads} reads with >1000 events`);
    await page.evaluate(() => window.fixture.correctDesktopLimit(12));
    const correctedLimit = width > 700 ? 12 : 5;
    assert.equal(await visibleRows(page), correctedLimit, 'corrected wide rows must actually be visible');
    await page.click('#open');
    assert.equal(await page.locator('#full li').count(), 1032);
    await page.locator('#scanner').fill('after-correction');
    await page.keyboard.press('Enter');
    await page.locator('#close').evaluate(button => button.click());
    assert.equal(await page.evaluate(() => document.activeElement.id), 'scanner');
    console.log('PASS follow-up ' + width + 'px: ' + correctedLimit + ' recent, history and delayed focus unchanged');
    await page.close();
  }
  const page = await browser.newPage();
  await page.goto(address + '?always-restore');
  await page.click('#open');
  await page.locator('#scanner').fill('counterexample');
  await page.keyboard.press('Enter');
  await page.locator('#close').evaluate(button => button.click());
  assert.equal(await page.evaluate(() => document.activeElement.id), 'open');
  console.log('PASS counterexample detected: unconditional opener restore loses scanner focus');
  await page.close();
} finally {
  try { await browser?.close(); } finally { server.close(); }
}
