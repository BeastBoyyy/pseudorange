import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from '../target/browser-test/node_modules/playwright-core/index.mjs';

const root = new URL('../', import.meta.url);
const capture = fileURLToPath(new URL('target/datasets/gps-l1-2022-03-27/GPS-L1-2022-03-27.sigmf-data', root));
const server = process.env.PSEUDORANGE_PREVIEW ?? 'http://127.0.0.1:4173/';
const browser = await chromium.launch({ channel: 'chromium', headless: true, args: ['--enable-unsafe-webgpu'] });
const csv = ['backend,run,elapsed_ms,adapter'];
try {
  const page = await browser.newPage();
  for (const backend of ['cpu', 'gpu']) {
    for (let run = 1; run <= 3; run++) {
      await page.goto(server);
      await page.locator('#capture').setInputFiles(capture);
      await page.locator('#backend').selectOption(backend);
      await page.getByRole('button', { name: 'Process capture' }).click();
      await page.waitForFunction(() => document.querySelector('#channel-count').textContent === '7 detected', null,
        { timeout: 30_000 });
      const display = await page.locator('#surface-label').innerText();
      const [adapter, measurement] = display.split(' · ');
      assert.ok(backend === 'cpu' ? adapter.startsWith('CPU') : adapter.startsWith('WebGPU'), display);
      const ms = Number(measurement.replace(' ms', ''));
      assert.ok(Number.isFinite(ms) && ms > 0, display);
      csv.push(`${backend},${run},${ms},${adapter}`);
      if (await page.locator('#stop').isEnabled()) await page.locator('#stop').click();
    }
  }
} finally {
  await browser.close();
}
await writeFile(new URL('bench/results/browser-acquisition.csv', root), csv.join('\n') + '\n');
console.log(csv.join('\n'));
