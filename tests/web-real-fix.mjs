import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from '../target/browser-test/node_modules/playwright-core/index.mjs';

const project = new URL('../', import.meta.url);
const read = path => fileURLToPath(new URL(path, project));
const base = 'target/datasets/gps-l1-2022-03-27/';
const raw = read(base + 'GPS-L1-2022-03-27.sigmf-data');
const nav = read(base + 'BRDC00IGS_R_20220860000_01D_MN.rnx');
const ecef = (await readFile(read('bench/results/real-fix.csv'), 'utf8'))
  .trim().split(/\r?\n/)[1].split(',').slice(1, 4).map(v => Number(v.replaceAll('"', '')));
const url = process.env.PSEUDORANGE_PREVIEW ?? 'http://127.0.0.1:4173/';
const browser = await chromium.launch({
  channel: 'chromium', headless: true,
  args: ['--no-first-run', '--enable-unsafe-webgpu'],
});
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
  const exceptions = [];
  page.on('pageerror', error => exceptions.push(error.message));
  await page.goto(url);
  await page.locator('#capture').setInputFiles(raw);
  await page.locator('#rinex').setInputFiles(nav);
  await page.locator('#week').fill('2203');
  const backend = process.env.PSEUDORANGE_BACKEND ?? 'cpu';
  await page.locator('#backend').selectOption(backend);
  await page.getByRole('button', { name: 'Process capture' }).click();
  await page.waitForFunction(() => document.querySelector('#status').textContent === 'Position fix', null, { timeout: 120_000 }).catch(async error => {
    throw new Error(await page.locator('#status').innerText(), { cause: error });
  });
  assert.deepEqual(exceptions, []);
  console.log(await page.locator('#surface-label').innerText());
  const estimate = JSON.parse(await page.locator('#map').getAttribute('data-ecef'));
  const distance = Math.hypot(...estimate.map((v, i) => v - ecef[i]));
  assert.ok(distance < 0.01, `CLI and browser differ by ${distance} m`);
  assert.equal(await page.locator('#frame-count').innerText(), '14 verified');
  await mkdir(read('target/showcase'), { recursive: true });
  await page.screenshot({ path: read('target/showcase/browser-' + backend + '-real-fix.png'), fullPage: true });
  console.log(`Browser ECEF ${estimate.map(v => v.toFixed(3)).join(', ')} m`);
  console.log(`3D difference vs millimetre-rounded CLI ${distance.toFixed(6)} m`);
  console.log('14 parity-verified subframes');
} finally {
  await browser.close();
}
