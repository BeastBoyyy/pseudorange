import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import init, { CaptureDecoder } from '../target/wasm-web/pseudorange_wasm.js';

const wasm = await readFile(new URL(
  '../target/wasm-web/pseudorange_wasm_bg.wasm', import.meta.url,
));
await init({ module_or_path: wasm });

const decoder = new CaptureDecoder('iq-i8', 4_000_000, 0);
assert.deepEqual(decoder.push(Uint8Array.of(128)), new Float32Array());
const decoded = decoder.push(Uint8Array.of(64, 32, 192));
assert.deepEqual(decoded, Float32Array.of(-1, 0.5, 0.25, -0.5));
decoder.finish();
decoder.free();

const truncated = new CaptureDecoder('iq-i8', 4_000_000, 0);
truncated.push(Uint8Array.of(128));
assert.throws(() => truncated.finish(), /incomplete sample/);
truncated.free();

assert.throws(() => new CaptureDecoder('wrong', 4_000_000, 0), /unknown raw sample format/);
console.log('WASM decoded two split IQ frames and rejected malformed input.');
