import landUrl from './assets/land.geojson?url';
import type { Fix } from './protocol';

type Point = [number, number];
type Geometry = { type: 'Polygon'; coordinates: Point[][] } | { type: 'MultiPolygon'; coordinates: Point[][][] };
type Land = { features: { geometry: Geometry }[] };

const land = fetch(landUrl).then(response => response.json() as Promise<Land>).catch(() => null);
const ink = '#a2b7c9';
const line = '#294154';
const cyan = '#66e6dd';

export interface Tap {
  early: Point;
  prompt: Point;
  late: Point;
}

function clear(canvas: HTMLCanvasElement) {
  const ctx = canvas.getContext('2d')!;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.font = '13px Consolas, monospace';
  ctx.fillStyle = ink;
  ctx.strokeStyle = line;
  ctx.lineWidth = 1;
  return ctx;
}

export function placeholder(canvas: HTMLCanvasElement, label: string) {
  const ctx = clear(canvas);
  ctx.textAlign = 'center';
  ctx.fillText(label, canvas.width / 2, canvas.height / 2);
  ctx.textAlign = 'left';
}

export function drawSurface(canvas: HTMLCanvasElement, power: Float32Array, rows: number, is3d: boolean) {
  if (!rows || !power.length) {
    placeholder(canvas, 'Correlation power appears after acquisition');
    return;
  }
  const ctx = clear(canvas);
  const cols = power.length / rows;
  const columns = 160;
  const cells = new Float32Array(columns * rows);
  const stride = cols / columns;
  let peak = 1;
  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < columns; col++) {
      let high = 0;
      for (let index = Math.floor(col * stride); index < Math.floor((col + 1) * stride); index++) {
        high = Math.max(high, power[row * cols + index]);
      }
      cells[row * columns + col] = high;
      peak = Math.max(peak, high);
    }
  }
  const { width: w, height: h } = canvas;
  const heat = (v: number) => Math.max(0, Math.log2(Math.max(1, v)) / Math.log2(Math.max(2, peak)));
  if (!is3d) {
    for (let row = 0; row < rows; row++) {
      for (let index = 0; index < columns; index++) {
        const intensity = heat(cells[row * columns + index]);
        ctx.fillStyle = `hsl(${206 - 38 * intensity} 70% ${10 + 59 * intensity}%)`;
        ctx.fillRect(index * w / columns, h - (row + 1) * h / rows, Math.ceil(w / columns), Math.ceil(h / rows));
      }
    }
    return;
  }
  ctx.lineWidth = 1.1;
  for (let row = rows - 1; row >= 0; row -= rows > 50 ? 2 : 1) {
    const depth = row / Math.max(1, rows - 1);
    const bottom = h * (0.87 - 0.42 * depth);
    const left = 34 + 125 * depth;
    const span = w - left - 28 - 20 * depth;
    ctx.beginPath();
    for (let index = 0; index < columns; index++) {
      const x = left + index / (columns - 1) * span;
      const y = bottom - 117 * heat(cells[row * columns + index]) ** 2;
      if (index === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = `hsla(${167 + 35 * depth}, 73%, ${64 - 20 * depth}%, 0.53)`;
    ctx.stroke();
  }
}

export function drawTracking(canvas: HTMLCanvasElement, taps: Tap[]) {
  if (!taps.length) {
    placeholder(canvas, 'Waiting for tracking epochs');
    return;
  }
  const ctx = clear(canvas);
  const { width: w, height: h } = canvas;
  ctx.beginPath();
  for (let step = 1; step < 8; step++) {
    const x = step * w / 8;
    ctx.moveTo(x, 8);
    ctx.lineTo(x, h - 8);
  }
  ctx.moveTo(0, h / 2);
  ctx.lineTo(w, h / 2);
  ctx.stroke();
  const maximum = Math.max(1e-8, ...taps.flatMap(tap => [Math.abs(tap.early[0]), Math.abs(tap.prompt[0]), Math.abs(tap.late[0])]));
  for (const [key, color] of [['early', '#f3bc70'], ['late', '#bcafff'], ['prompt', cyan]] as const) {
    ctx.beginPath();
    taps.forEach((tap, n) => {
      const x = 12 + n * (w - 24) / Math.max(1, taps.length - 1);
      const y = h / 2 - tap[key][0] / maximum * (h / 2 - 15);
      if (n) ctx.lineTo(x, y);
      else ctx.moveTo(x, y);
    });
    ctx.strokeStyle = color;
    ctx.lineWidth = key === 'prompt' ? 2 : 1;
    ctx.stroke();
  }
}

export function drawConstellation(canvas: HTMLCanvasElement, taps: Tap[]) {
  if (!taps.length) {
    placeholder(canvas, 'Waiting for prompt I/Q');
    return;
  }
  const ctx = clear(canvas);
  const { width: w, height: h } = canvas;
  ctx.beginPath();
  ctx.moveTo(12, h / 2);
  ctx.lineTo(w - 12, h / 2);
  ctx.moveTo(w / 2, 12);
  ctx.lineTo(w / 2, h - 12);
  ctx.stroke();
  ctx.fillText('I', w - 25, h / 2 - 8);
  ctx.fillText('Q', w / 2 + 8, 26);
  const maximum = Math.max(1e-8, ...taps.flatMap(tap => tap.prompt.map(Math.abs)));
  const scale = Math.min(w, h) * 0.4 / maximum;
  for (const { prompt: [i, q] } of taps) {
    ctx.beginPath();
    ctx.fillStyle = '#66e6dd97';
    ctx.arc(w / 2 + i * scale, h / 2 - q * scale, 3, 0, Math.PI * 2);
    ctx.fill();
  }
}

export async function drawMap(canvas: HTMLCanvasElement, fix: Fix | null) {
  const dataset = await land;
  const ctx = clear(canvas);
  const { width: w, height: h } = canvas;
  const project = (lon: number, lat: number): Point => [
    (lon + 180) * w / 360, (90 - lat) * h / 180,
  ];
  ctx.beginPath();
  for (let lon = -150; lon <= 150; lon += 30) {
    const [x] = project(lon, 0);
    ctx.moveTo(x, 0);
    ctx.lineTo(x, h);
  }
  for (let lat = -60; lat <= 60; lat += 30) {
    const [, y] = project(0, lat);
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
  }
  ctx.stroke();
  ctx.fillStyle = '#244250';
  ctx.strokeStyle = '#476876';
  for (const { geometry } of dataset?.features ?? []) {
    const polygons = geometry.type === 'Polygon' ? [geometry.coordinates] : geometry.coordinates;
    for (const polygon of polygons) {
      ctx.beginPath();
      for (const ring of polygon) {
        ring.forEach(([lon, lat], index) => {
          const [x, y] = project(lon, lat);
          if (index) ctx.lineTo(x, y);
          else ctx.moveTo(x, y);
        });
        ctx.closePath();
      }
      ctx.fill('evenodd');
      ctx.stroke();
    }
  }
  if (!fix) return;
  ctx.beginPath();
  for (let index = 0; index < fix.iterations.length; index += 2) {
    const [x, y] = project(fix.iterations[index + 1], fix.iterations[index]);
    if (index) ctx.lineTo(x, y);
    else ctx.moveTo(x, y);
  }
  ctx.lineWidth = 2;
  ctx.strokeStyle = '#f3bc70';
  ctx.stroke();
  const [x, y] = project(fix.lon, fix.lat);
  ctx.strokeStyle = cyan;
  ctx.beginPath();
  ctx.arc(x, y, 10, 0, Math.PI * 2);
  ctx.stroke();
  ctx.fillStyle = cyan;
  ctx.beginPath();
  ctx.arc(x, y, 4, 0, Math.PI * 2);
  ctx.fill();
}

export function drawSky(canvas: HTMLCanvasElement, sky: number[]) {
  const ctx = clear(canvas);
  const x = canvas.width / 2;
  const y = canvas.height / 2;
  const radius = Math.min(x, y) - 27;
  for (const fraction of [1, 2 / 3, 1 / 3]) {
    ctx.beginPath();
    ctx.arc(x, y, radius * fraction, 0, Math.PI * 2);
    ctx.stroke();
  }
  ctx.beginPath();
  ctx.moveTo(x - radius, y);
  ctx.lineTo(x + radius, y);
  ctx.moveTo(x, y - radius);
  ctx.lineTo(x, y + radius);
  ctx.stroke();
  ctx.fillText('N', x - 4, y - radius - 8);
  ctx.fillText('E', x + radius + 8, y + 4);
  ctx.fillText('S', x - 4, y + radius + 16);
  ctx.fillText('W', x - radius - 17, y + 4);
  const occupied: Point[] = [];
  for (let index = 0; index < sky.length; index += 3) {
    const [prn, az, el] = sky.slice(index, index + 3);
    if (el < 0) continue;
    const angle = az * Math.PI / 180;
    const range = radius * (1 - el / 90);
    const px = x + range * Math.sin(angle);
    const py = y - range * Math.cos(angle);
    ctx.beginPath();
    ctx.fillStyle = cyan;
    ctx.arc(px, py, 4, 0, Math.PI * 2);
    ctx.fill();
    const candidates: Point[] = [[px+8,py+4],[px-24,py+4],[px-8,py-9],[px-8,py+20]];
    const label = candidates.find(([a,b])=>occupied.every(([u,v])=>Math.abs(a-u)>18 || Math.abs(b-v)>14)) ?? candidates[0];
    occupied.push(label);
    ctx.fillText(String(prn).padStart(2, '0'), ...label);
  }
}
