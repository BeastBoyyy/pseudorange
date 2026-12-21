import assert from 'node:assert/strict';
import { createReadStream } from 'node:fs';
import { readFile } from 'node:fs/promises';
import init, { BrowserReceiver } from '../target/wasm-web/pseudorange_wasm.js';

const base = new URL('../target/datasets/gps-l1-2022-03-27/', import.meta.url);
const raw = new URL('GPS-L1-2022-03-27.sigmf-data', base);
const nav = new URL('BRDC00IGS_R_20220860000_01D_MN.rnx', base);
const manifest = new URL('../bench/results/real-fix.csv', import.meta.url);
const binary = new URL('../target/wasm-web/pseudorange_wasm_bg.wasm', import.meta.url);
await init({ module_or_path: await readFile(binary) });

const cli = (await readFile(manifest, 'utf8')).trim().split(/\r?\n/)[1]
  .split(',').slice(1, 4).map(value => Number(value.replaceAll('"', '')));
const receiver = new BrowserReceiver('iq-i16', 4_000_000, 0, 2203, await readFile(nav, 'utf8'), 12);
let frames = 0;
for await (const bytes of createReadStream(raw, { highWaterMark: 64 * 1024 })) {
  receiver.push(bytes);
  frames += receiver.take_frames().length / 14;
}
receiver.finish();
assert.equal(receiver.acquisitions().length / 4, 7);
assert.equal(receiver.surface_frequencies().length, 81);
assert.equal(receiver.surface_power().length, 81 * 4096);
assert.equal(frames, 14);
const fix = receiver.fix();
assert.equal(fix.gps_week, 2203);
const wasm = [...fix.ecef_m()];
const error = Math.hypot(...wasm.map((value, index) => value - cli[index]));
assert.ok(error < 0.01, `CLI and WASM differ by ${error} m`);
console.log(`WASM ECEF ${wasm.map(value => value.toFixed(3)).join(', ')} m`);
console.log(`3D difference vs CLI's millimetre-rounded output ${error.toFixed(6)} m`);
fix.free();
receiver.free();
