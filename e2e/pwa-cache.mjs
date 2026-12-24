#!/usr/bin/env node
// The offline copy follows the last version served, so a stopped node never brings back an older app. Usage: node e2e/pwa-cache.mjs
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';

const root = new URL('../', import.meta.url);
const { chromium } = createRequire(new URL('web/package.json', root))('playwright-core');
let version = 'old';
const server = createServer((req, res) => {
  const js = req.url === '/sw.js';
  res.setHeader('content-type', js ? 'text/javascript' : 'text/html');
  res.end(js ? readFileSync(new URL('web/public/sw.js', root)) : `<!doctype html><p>${req.url === '/oauth/callback' ? 'Signed in' : version}</p>`);
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));
const url = `http://127.0.0.1:${server.address().port}/`;
const browser = await chromium.launch({ channel: 'chrome', headless: true });
try {
  const context = await browser.newContext();
  const page = await context.newPage();
  const shown = () => page.locator('p').innerText();
  const cached = () => page.evaluate(async () => (await caches.match('/'))?.text());
  await page.goto(url);
  await page.evaluate(async () => {
    const controlled = new Promise((done) => navigator.serviceWorker.addEventListener('controllerchange', done, { once: true }));
    await navigator.serviceWorker.register('/sw.js');
    await controlled;
  });
  assert.match(await cached(), /old/);
  version = 'new';
  await page.reload();
  assert.equal(await shown(), 'new');
  for (let i = 0; i < 40 && !/new/.test(await cached()); i++) await page.waitForTimeout(50);
  const signIn = await context.newPage();
  await signIn.goto(url + 'oauth/callback');
  assert.equal(await signIn.locator('p').innerText(), 'Signed in');
  await signIn.waitForTimeout(300);
  await signIn.close();
  server.closeAllConnections();
  await new Promise((done) => server.close(done));
  await page.reload();
  assert.equal(await shown(), 'new', 'a stopped node must not bring back the old app');
  console.log('PASS the offline copy is the last app version served, not another page of the node');
} finally {
  await browser.close();
  server.close();
}
