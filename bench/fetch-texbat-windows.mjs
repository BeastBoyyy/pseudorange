import { mkdir, stat, writeFile } from 'node:fs/promises';

const destination = new URL('../target/datasets/texbat-windows/', import.meta.url);
await mkdir(destination, { recursive: true });
const base = 'https://rnl-data.ae.utexas.edu/datastore/texbat/';
const rate = 25_000_000;
const frameBytes = 4;
const windowBytes = rate * frameBytes * 0.010;

for (const capture of ['cleanStatic', 'ds3']) {
  for (const seconds of [60, 170, 200, 240]) {
    const url = new URL(`${capture}-${seconds}s.iq`, destination);
    if ((await stat(url).catch(() => null))?.size === windowBytes) continue;
    const start = rate * frameBytes * seconds;
    const end = start + windowBytes - 1;
    const response = await fetch(base + capture + '.bin', {
      headers: { Range: `bytes=${start}-${end}` },
      signal: AbortSignal.timeout(30_000),
    });
    if (response.status !== 206 || !response.headers.get('content-range')?.startsWith(`bytes ${start}-${end}/`)) {
      await response.body?.cancel();
      throw new Error(`Archive refused the requested test window for ${capture}`);
    }
    const data = new Uint8Array(await response.arrayBuffer());
    if (data.byteLength !== windowBytes) throw new Error('Truncated test window');
    await writeFile(url, data);
  }
}
