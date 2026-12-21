import { mkdir, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from '../target/browser-test/node_modules/playwright-core/index.mjs';

const root = new URL('../', import.meta.url);
const path = relative => fileURLToPath(new URL(relative, root));
const destination = path('target/showcase');
await mkdir(destination, { recursive: true });
const browser = await chromium.launch({ channel: 'chromium', headless: true, args: ['--enable-unsafe-webgpu'] });
const start = Date.now();
const context = await browser.newContext({
  viewport: { width: 1280, height: 840 },
  recordVideo: { dir: destination, size: { width: 1120, height: 735 } },
});
const marks = {};
try {
  const page = await context.newPage();
  const video = page.video();
  const base = 'target/datasets/gps-l1-2022-03-27/';
  await page.goto(process.env.PSEUDORANGE_PREVIEW ?? 'http://127.0.0.1:4173/');
  await page.waitForTimeout(650);
  await page.locator('#capture').setInputFiles(path(base + 'GPS-L1-2022-03-27.sigmf-data'));
  await page.locator('#rinex').setInputFiles(path(base + 'BRDC00IGS_R_20220860000_01D_MN.rnx'));
  await page.locator('#week').fill('2203');
  await page.locator('#backend').selectOption('gpu');
  marks.acquisition = (Date.now() - start) / 1000;
  await page.getByRole('button', { name: 'Process capture' }).click();
  await page.waitForFunction(() => document.querySelector('#channel-count').textContent === '7 detected');
  await page.waitForTimeout(700);

  await page.evaluate(() => document.querySelector('#track-title').closest('section').scrollIntoView());
  marks.tracking = (Date.now() - start) / 1000;
  await page.waitForTimeout(900);

  await page.waitForFunction(() => document.querySelector('#frame-count').textContent !== '0 verified');
  await page.evaluate(() => document.querySelector('#nav-title').closest('section').scrollIntoView({ block: 'center' }));
  marks.navigation = (Date.now() - start) / 1000;
  await page.waitForTimeout(900);

  await page.waitForFunction(() => document.querySelector('#status').textContent === 'Position fix', null, { timeout: 120_000 });
  await page.evaluate(() => document.querySelector('#fix-title').closest('section').scrollIntoView());
  marks.position = (Date.now() - start) / 1000;
  await page.waitForTimeout(2300);
  marks.end = (Date.now() - start) / 1000;
  await context.close();
  await video.saveAs(path('target/showcase/pipeline.webm'));
  await writeFile(path('target/showcase/timing.json'), JSON.stringify(marks));
} finally {
  await browser.close();
}
