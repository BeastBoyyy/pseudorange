import shader from './acquisition.wgsl?raw';

const bins = 4096;
const prns = 32;
const limitHz = 10_000;
const stepHz = 250;
const rows = 2 * limitHz / stepHz + 1;

export async function gpuAcquisition(
  grid: Float32Array, chips: Int32Array, threshold: number, surfacePrn: number,
) {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: 'high-performance' });
  if (!adapter || adapter.limits.maxComputeWorkgroupStorageSize < bins * 8) {
    throw new Error('WebGPU needs 32 KiB of workgroup memory for the acquisition FFT');
  }
  const device = await adapter.requestDevice({ requiredLimits: { maxComputeWorkgroupStorageSize: bins * 8 } });
  const periods = grid.length / (2 * bins);
  const buffers: GPUBuffer[] = [];

  function buffer(size: number, usage: GPUBufferUsageFlags, data?: ArrayBufferView) {
    const out = device.createBuffer({ size, usage, mappedAtCreation: Boolean(data) });
    buffers.push(out);
    if (data) {
      new Uint8Array(out.getMappedRange()).set(new Uint8Array(data.buffer, data.byteOffset, data.byteLength));
      out.unmap();
    }
    return out;
  }

  try {
    const module = device.createShaderModule({ label: 'GPS C/A parallel correlation', code: shader });
    const compilation = await module.getCompilationInfo();
    const errors = compilation.messages.filter(message => message.type === 'error');
    if (errors.length) throw new Error(errors.map(error => `line ${error.lineNum}: ${error.message}`).join(' '));

    const storage = GPUBufferUsage.STORAGE;
    const roots = Float32Array.from({ length: bins }, (_, element) => {
      const angle = -2 * Math.PI * Math.floor(element / 2) / bins;
      return element % 2 === 0 ? Math.cos(angle) : Math.sin(angle);
    });
    const settings = new Int32Array([periods, rows, -limitHz, stepHz]);
    const cells = prns * rows * bins;
    const bindings = [
      buffer(settings.byteLength, GPUBufferUsage.UNIFORM, settings),
      buffer(grid.byteLength, storage, grid),
      buffer(chips.byteLength, storage, chips),
      buffer(rows * periods * bins * 8, storage),
      buffer(prns * bins * 8, storage),
      buffer(cells * 4, storage | GPUBufferUsage.COPY_SRC),
      buffer(roots.byteLength, storage, roots),
    ];
    const bindingTypes: GPUBufferBindingType[] = [
      'uniform', 'read-only-storage', 'read-only-storage', 'storage', 'storage', 'storage', 'read-only-storage',
    ];
    const bindGroupLayout = device.createBindGroupLayout({
      entries: bindingTypes.map((type, binding) => ({ binding, visibility: GPUShaderStage.COMPUTE, buffer: { type } })),
    });
    const layout = device.createPipelineLayout({ bindGroupLayouts: [bindGroupLayout] });
    const bindGroup = device.createBindGroup({
      layout: bindGroupLayout,
      entries: bindings.map((buffer, binding) => ({ binding, resource: { buffer } })),
    });
    const work = [
      { entryPoint: 'transform_code', x: prns, y: 1 },
      { entryPoint: 'wipe_and_transform', x: rows, y: periods },
      { entryPoint: 'correlate', x: prns, y: rows },
    ];
    const pipelines = await Promise.all(work.map(({ entryPoint }) =>
      device.createComputePipelineAsync({ layout, compute: { module, entryPoint } }),
    ));
    const readback = buffer(cells * 4, GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ);
    const begin = performance.now();
    const encoder = device.createCommandEncoder();
    work.forEach(({ x, y }, index) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(pipelines[index]);
      pass.setBindGroup(0, bindGroup);
      pass.dispatchWorkgroups(x, y);
      pass.end();
    });
    encoder.copyBufferToBuffer(bindings[5], 0, readback, 0, cells * 4);
    device.queue.submit([encoder.finish()]);
    await readback.mapAsync(GPUMapMode.READ);
    const gpuMs = performance.now() - begin;
    const result = reduce(new Float32Array(readback.getMappedRange()), threshold, surfacePrn);
    readback.unmap();
    return {
      ...result, gpuMs,
      adapter: adapter.info.description || [adapter.info.vendor, adapter.info.architecture].filter(Boolean).join(' '),
    };
  } finally {
    for (const buffer of buffers) buffer.destroy();
    device.destroy();
  }
}

function reduce(full: Float32Array, threshold: number, surfacePrn: number) {
  const frequencies = Int32Array.from({ length: rows }, (_, row) => row * stepHz - limitHz);
  const candidates: { peak: number[]; shape: number }[] = [];
  const powers = new Float32Array(rows * bins);
  for (let prn = 1; prn <= prns; prn++) {
    let best = [prn, 0, 0, 0];
    let bestShape = 0;
    for (let row = 0; row < rows; row++) {
      const first = ((prn - 1) * rows + row) * bins;
      let sum = 0;
      let peak = 0;
      let index = 0;
      for (let bin = 0; bin < bins; bin++) {
        const power = full[first + bin];
        sum += power;
        if (power > peak) {
          peak = power;
          index = bin;
        }
      }
      const scale = sum ? bins / sum : 0;
      const score = peak * scale;
      if (score > best[3]) {
        const left = full[first + (index + bins - 1) % bins];
        const right = full[first + (index + 1) % bins];
        const curve = 2 * (left - 2 * peak + right);
        const offset = curve < 0 ? (left - right) / curve : 0;
        const delay = ((index + offset + bins) % bins) * 1023 / bins;
        let sidelobe = 0;
        for (let bin = 0; bin < bins; bin++) {
          const distance = Math.abs(bin - index);
          if (Math.min(distance, bins - distance) > 6) sidelobe = Math.max(sidelobe, full[first + bin]);
        }
        bestShape = peak / Math.max(sidelobe, 1e-38);
        best = [prn, delay, frequencies[row], score];
      }
      if (prn === surfacePrn) {
        for (let bin = 0; bin < bins; bin++) powers[row * bins + bin] = full[first + bin] * scale;
      }
    }
    candidates.push({ peak: best, shape: bestShape });
  }
  const testShape = candidates.some(({ peak }) => peak[3] >= 8 * threshold);
  const detections = candidates.filter(({ peak, shape }) => peak[3] >= threshold && (!testShape || shape >= 2))
    .map(({ peak }) => peak);
  detections.sort((left, right) => right[3] - left[3]);
  return { peaks: Float64Array.from(detections.flat()), powers, frequencies };
}
