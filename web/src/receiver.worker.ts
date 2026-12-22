import init, { BrowserBursts, BrowserReceiver, acquisition_bytes, browser_threshold, ca_chips, prepare_gpu_grid } from '../pkg/pseudorange_wasm.js';
import { gpuAcquisition } from './gpu';
import type { Fix, ReceiverMessage, Setup } from './protocol';

const worker = self as unknown as DedicatedWorkerGlobalScope;
const send = (message: ReceiverMessage, transfer: Transferable[] = []) => worker.postMessage(message, transfer);
const chunkBytes = 256 * 1024;

worker.onmessage = (event: MessageEvent<Setup>) => {
  void process(event.data).catch((error: unknown) => {
    send({ type: 'error', message: error instanceof Error ? error.message : String(error) });
  });
};

async function process(setup: Setup) {
  send({ type: 'status', message: 'Starting receiver' });
  await init();
  const nav = setup.nav ? await setup.nav.text() : '';
  if (setup.startTow !== undefined) return sparse(setup, nav, setup.startTow);
  const receiver = new BrowserReceiver(
    setup.format, setup.rate, setup.ifHz, setup.week, nav, setup.surfacePrn,
  );
  try {
    let acquired = false;
    const searchStart = performance.now();
    if (setup.backend === 'gpu') {
      send({ type: 'status', message: 'Searching on WebGPU' });
      const length = acquisition_bytes(setup.format, setup.rate);
      const warmup = new Uint8Array(await setup.file.slice(0, length).arrayBuffer());
      const grid = prepare_gpu_grid(setup.format, setup.rate, setup.ifHz, warmup);
      const { peaks, powers, frequencies, adapter } = await gpuAcquisition(grid, ca_chips(), browser_threshold(), setup.surfacePrn);
      receiver.seed(peaks);
      acquired = true;
      send({ type: 'acquired', backend: `WebGPU ${adapter}`.trim(), elapsedMs: performance.now() - searchStart,
        peaks, powers, frequencies }, [peaks.buffer, powers.buffer, frequencies.buffer]);
    }
    let latest: Fix | null = null;
    let lastUpdate = -Infinity;
    for (let offset = 0; offset < setup.file.size; offset += chunkBytes) {
      const end = Math.min(offset + chunkBytes, setup.file.size);
      const bytes = new Uint8Array(await setup.file.slice(offset, end).arrayBuffer());
      const epochs = receiver.push(bytes);
      const frames = receiver.take_frames();
      if (!acquired && receiver.has_acquisition()) {
        acquired = true;
        const peaks = receiver.acquisitions();
        const powers = receiver.surface_power();
        const frequencies = receiver.surface_frequencies();
        send({ type: 'acquired', backend: 'CPU / WASM', elapsedMs: performance.now() - searchStart, peaks, powers, frequencies }, [peaks.buffer, powers.buffer, frequencies.buffer]);
      }
      const now = performance.now();
      if (frames.length || now - lastUpdate >= 90 || end === setup.file.size) {
        lastUpdate = now;
        latest = readFix(receiver) ?? latest;
        send({ type: 'progress', bytes: end, total: setup.file.size, epochs, frames, fix: latest },
          [epochs.buffer, frames.buffer]);
      }
    }
    receiver.finish();
    send({ type: 'done', fix: readFix(receiver) ?? latest });
  } finally {
    receiver.free();
  }
}

function readFix(receiver: BrowserReceiver | BrowserBursts): Fix | null {
  try {
    const solution = receiver.fix();
    try {
      return {
        week: solution.gps_week, tow: solution.tow_seconds, lat: solution.latitude_deg,
        lon: solution.longitude_deg, alt: solution.altitude_m, ecef: Array.from(solution.ecef_m()),
        iterations: Array.from(solution.iterations()), sky: Array.from(solution.sky()),
      };
    } finally {
      solution.free();
    }
  } catch {
    return null;
  }
}

async function sparse(setup: Setup, nav: string, tow: number) {
  const rx = new BrowserBursts(setup.format, setup.rate, setup.ifHz, setup.week, tow, nav, setup.file.size);
  try {
    const length = rx.window_bytes();
    if (setup.file.size < length) throw new Error('Capture needs at least 8 ms');
    const windows = 1 + Math.floor((setup.file.size - length) / rx.offset_bytes(1));
    let bytes = 0;
    const read = async (offset: number, width: number) => {
      const raw = new Uint8Array(await setup.file.slice(offset, offset + width).arrayBuffer());
      bytes += raw.byteLength;
      return raw;
    };
    let latest: Fix | null = null;
    let calibration: number[] = [];
    send({type: 'status', message: 'Searching the first 8 ms'});
    for (let second = 0; second < windows; second++) {
      const ready = rx.push(second, await read(rx.offset_bytes(second), length));
      if (ready && !latest) {
        const [width, ...starts] = rx.clock_plan();
        if (starts.length) {
          send({type: 'status', message: 'Checking navigation timing'});
          const pieces = new Uint8Array(width * starts.length);
          for (const [i,offset] of starts.entries()) pieces.set(await read(offset,width), i * width);
          calibration = Array.from(rx.calibrate(pieces));
        }
      }
      const fix = ready ? readFix(rx) : null;
      if (fix) latest = fix;
      send({type: 'burst', point: {second,fix,before: Array.from(rx.unanchored())},
        bytes, total: setup.file.size, windows, calibration});
    }
    send({type:'done', fix:latest});
  } finally { rx.free(); }
}
