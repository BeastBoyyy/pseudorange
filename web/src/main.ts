import './style.css';
import { clearSparse, updateSparse } from './sparse';
import { drawConstellation, drawMap, drawSky, drawSurface, drawTracking } from './plots';
import type { Tap } from './plots';
import type { Fix, ReceiverMessage, Setup } from './protocol';

function element<T extends HTMLElement>(id: string): T {
  return document.getElementById(id) as T;
}

const capture = element<HTMLInputElement>('capture');
const rinex = element<HTMLInputElement>('rinex');
const week = element<HTMLInputElement>('week');
const drop = element<HTMLLabelElement>('drop');
const setupForm = element<HTMLFormElement>('setup');
const startButton = element<HTMLButtonElement>('start');
const stopButton = element<HTMLButtonElement>('stop');
const channels = element<HTMLTableSectionElement>('channels');
const progress = element<HTMLProgressElement>('progress');
const surfaceMode = element<HTMLSelectElement>('surface-mode');
const surface = element<HTMLCanvasElement>('surface');
const tracking = element<HTMLCanvasElement>('tracking');
const constellation = element<HTMLCanvasElement>('constellation');
const map = element<HTMLCanvasElement>('map');
const sky = element<HTMLCanvasElement>('sky');
const frameList = element<HTMLOListElement>('frames');

interface Channel {
  prn: number;
  delay: number;
  doppler: number;
  cn0: number | null;
  locked: boolean;
  taps: Tap[];
}

const mode = element<HTMLSelectElement>('mode');
const startTow = element<HTMLInputElement>('start-tow');
function switchMode() {
  const sparse = mode.value === 'bursts';
  startTow.disabled = !sparse;
  startTow.required = rinex.required = sparse;
  element('nav-hint').textContent = sparse ? '(required)' : '(optional)';
  element('tow-label').hidden = !sparse;
  for (const name of ['prn','backend']) {
    element(name + '-label').hidden = sparse;
    element<HTMLInputElement>(name).disabled = sparse;
  }
  for (const panel of document.querySelectorAll<HTMLElement>('.stage-grid > section')) {
    if (panel.classList.contains('fix') || panel.querySelector('#sky')) continue;
    panel.hidden = panel.classList.contains('sparse') !== sparse;
  }
  element('progress-caption').textContent = sparse ? '8 ms per second · CPU / WASM · continuous sample clock required' : 'Sample data stays on this device.';
  reset();
}
mode.addEventListener('change',switchMode);
let worker: Worker | undefined;
let selectedPrn: number | null = null;
let power = new Float32Array();
let frequencies = new Int32Array();
let frameCount = 0;
const channelState = new Map<number, Channel>();

week.value = String(Math.floor((Date.now() / 1000 - 315_964_800 + 18) / 604_800));
capture.addEventListener('change', () => {
  element('file-name').textContent = capture.files?.[0]?.name ?? 'Drop or choose an IQ / IF capture';
});
drop.addEventListener('dragover', event => {
  event.preventDefault();
  drop.classList.add('drag');
});
drop.addEventListener('dragleave', () => drop.classList.remove('drag'));
drop.addEventListener('drop', event => {
  event.preventDefault();
  drop.classList.remove('drag');
  const files = event.dataTransfer?.files;
  const file = files?.[0];
  if (file && files) {
    capture.files = files;
    capture.dispatchEvent(new Event('change'));
  }
});
stopButton.addEventListener('click', () => {
  worker?.terminate();
  worker = undefined;
  report('Processing stopped');
  setBusy(false);
});
surfaceMode.addEventListener('change', showSurface);
setupForm.addEventListener('submit', event => {
  event.preventDefault();
  const file = capture.files?.[0];
  if (!file) return;
  const setup: Setup = {
    file, startTow: mode.value === 'bursts' ? startTow.valueAsNumber : undefined, nav: rinex.files?.[0] ?? null, format: element<HTMLSelectElement>('format').value,
    rate: element<HTMLInputElement>('rate').valueAsNumber, ifHz: element<HTMLInputElement>('if-hz').valueAsNumber,
    backend: element<HTMLSelectElement>('backend').value === 'gpu' ? 'gpu' : 'cpu',
    week: week.valueAsNumber, surfacePrn: element<HTMLInputElement>('prn').valueAsNumber,
  };
  reset();
  setBusy(true);
  worker = new Worker(new URL('./receiver.worker.ts', import.meta.url), { type: 'module' });
  worker.onmessage = ({ data }: MessageEvent<ReceiverMessage>) => receive(data);
  worker.onerror = event => finish(event.message || 'Receiver worker failed');
  worker.postMessage(setup);
});
channels.addEventListener('click', event => {
  const target = (event.target as HTMLElement).closest<HTMLButtonElement>('button[data-prn]');
  if (!target) return;
  selectedPrn = Number(target.dataset.prn);
  showChannels();
  showTracking();
});
switchMode();

function receive(message: ReceiverMessage) {
  switch (message.type) {
    case 'burst':
      updateSparse(message);
      progress.value = (message.point.second + 1) / message.windows;
      element('progress-caption').textContent = 'Window ' + (message.point.second + 1) + ' of ' + message.windows + ' · ' + (message.total / 1e6).toFixed(2) + ' MB file';
      if (message.point.fix) showFix(message.point.fix);
      break;
    case 'status':
      report(message.message);
      break;
    case 'acquired':
      power = new Float32Array(message.powers);
      frequencies = new Int32Array(message.frequencies);
      for (let offset = 0; offset < message.peaks.length; offset += 4) {
        const prn = message.peaks[offset];
        channelState.set(prn, {
          prn, delay: message.peaks[offset + 1], doppler: message.peaks[offset + 2],
          cn0: null, locked: false, taps: [],
        });
        selectedPrn ??= prn;
      }
      showSurface();
      element('surface-label').textContent = message.backend + ' · ' + message.elapsedMs.toFixed(0) + ' ms';
      showChannels();
      report(channelState.size ? 'Tracking acquired channels' : 'No satellites detected');
      break;
    case 'progress':
      progress.value = message.bytes / message.total;
      element('progress-caption').textContent = `${(message.bytes / 1e6).toFixed(1)} of ${(message.total / 1e6).toFixed(1)} MB processed`;
      updateEpochs(message.epochs);
      showChannels();
      showTracking();
      updateFrames(message.frames);
      showFix(message.fix);
      break;
    case 'done':
      showFix(message.fix);
      finish(message.fix ? 'Position fix' : 'Capture processed · no position fix');
      break;
    case 'error':
      finish(message.message);
      break;
  }
}

function reset() {
  clearSparse();
  channelState.clear();
  selectedPrn = null;
  power = new Float32Array();
  frequencies = new Int32Array();
  frameCount = 0;
  progress.value = 0;
  frameList.innerHTML = '<li class="empty">Waiting for parity-verified LNAV data</li>';
  element('frame-count').textContent = '0 verified';
  showSurface();
  showChannels();
  showTracking();
  showFix(null);
}

function setBusy(busy: boolean) {
  mode.disabled = busy;
  startButton.disabled = busy;
  stopButton.disabled = !busy;
}

function finish(message: string) {
  worker?.terminate();
  worker = undefined;
  setBusy(false);
  report(message);
}

function report(message: string) {
  element('status').textContent = message;
}

function showSurface() {
  drawSurface(surface, power, frequencies.length, surfaceMode.value === '3d');
}

function updateEpochs(epochs: Float64Array) {
  for (let offset = 0; offset < epochs.length; offset += 12) {
    const channel = channelState.get(epochs[offset]);
    if (!channel) continue;
    channel.doppler = epochs[offset + 2];
    channel.cn0 = Number.isFinite(epochs[offset + 3]) ? epochs[offset + 3] : null;
    channel.locked = Boolean(epochs[offset + 4]);
    channel.taps.push({
      early: [epochs[offset + 5], epochs[offset + 6]],
      prompt: [epochs[offset + 7], epochs[offset + 8]],
      late: [epochs[offset + 9], epochs[offset + 10]],
    });
  }
  for (const channel of channelState.values()) {
    if (channel.taps.length > 126) channel.taps = channel.taps.slice(-126);
  }
}

function showChannels() {
  element('channel-count').textContent = `${channelState.size} detected`;
  if (!channelState.size) {
    channels.innerHTML = '<tr><td colspan="5" class="empty">No acquired channels</td></tr>';
    return;
  }
  channels.innerHTML = [...channelState.values()].sort((a, b) => a.prn - b.prn).map(channel => {
    const selected = selectedPrn === channel.prn;
    return `<tr><td><button type="button" data-prn="${channel.prn}" aria-pressed="${selected}">${String(channel.prn).padStart(2, '0')}</button></td>
      <td>${channel.delay.toFixed(2)}</td><td>${channel.doppler.toFixed(0)}</td>
      <td>${channel.cn0?.toFixed(1) ?? '—'}</td><td class="${channel.locked ? 'locked' : ''}">${channel.locked ? 'Locked' : 'Pull-in'}</td></tr>`;
  }).join('');
}

function showTracking() {
  const channel = selectedPrn === null ? undefined : channelState.get(selectedPrn);
  element('track-prn').textContent = channel ? `PRN ${channel.prn}` : 'Select a channel';
  drawTracking(tracking, channel?.taps ?? []);
  drawConstellation(constellation, channel?.taps ?? []);
}

function updateFrames(frames: Float64Array) {
  if (!frames.length) return;
  if (!frameCount) frameList.replaceChildren();
  for (let index = 0; index < frames.length; index += 14) {
    const [prn, id, tow, endSample] = frames.slice(index, index + 4);
    const words = [...frames.slice(index + 4, index + 14)];
    const row = document.createElement('li');
    const details = document.createElement('small');
    details.textContent = `PRN ${prn} · SF ${id} · next TOW ${tow} s · sample ${endSample.toFixed(2)}`;
    const bits = document.createElement('p');
    bits.textContent = words.map(word => word.toString(16).padStart(6, '0')).join(' ');
    row.append(details, bits);
    frameList.prepend(row);
    if (frameList.childElementCount > 40) frameList.lastElementChild?.remove();
    frameCount++;
  }
  element('frame-count').textContent = `${frameCount} verified`;
}

function showFix(fix: Fix | null) {
  element('fix-ready').textContent = fix ? `GPS week ${fix.week}` : 'Waiting for a fix';
  element('lat').textContent = fix ? `${fix.lat.toFixed(8)}°` : '—';
  element('lon').textContent = fix ? `${fix.lon.toFixed(8)}°` : '—';
  element('alt').textContent = fix ? `${fix.alt.toFixed(2)} m` : '—';
  element('tow').textContent = fix ? `${fix.tow.toFixed(6)} s` : '—';
  if (fix) {
    map.dataset.ecef = JSON.stringify(fix.ecef);
  } else {
    delete map.dataset.ecef;
  }
  void drawMap(map, fix);
  drawSky(sky, fix?.sky ?? []);
}
