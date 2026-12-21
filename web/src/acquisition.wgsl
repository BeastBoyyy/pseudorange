const N: u32 = 4096u;
const LANES: u32 = 128u;
const PRN_LENGTH: u32 = 1023u;
const TAU: f32 = 6.283185307179586;

struct Search {
    periods: u32,
    rows: u32,
    minimum_hz: i32,
    spacing_hz: i32,
}

@group(0) @binding(0) var<uniform> search: Search;
@group(0) @binding(1) var<storage, read> samples: array<vec2f>;
@group(0) @binding(2) var<storage, read> chips: array<i32>;
@group(0) @binding(3) var<storage, read_write> signal_fft: array<vec2f>;
@group(0) @binding(4) var<storage, read_write> code_fft: array<vec2f>;
@group(0) @binding(5) var<storage, read_write> powers: array<f32>;
@group(0) @binding(6) var<storage, read> roots: array<vec2f>;

var<workgroup> scratch: array<vec2f, 4096>;

fn mul(a: vec2f, b: vec2f) -> vec2f {
    return vec2f(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

fn bit_reverse(index: u32) -> u32 {
    return reverseBits(index) >> 20u;
}

fn fft(lane: u32, sign: f32) {
    for (var width = 2u; width <= N; width *= 2u) {
        let half_width = width / 2u;
        for (var index = lane; index < N / 2u; index += LANES) {
            let offset = index % half_width;
            let left = index / half_width * width + offset;
            let right = left + half_width;
            let root = roots[offset * N / width];
            let a = scratch[left];
            let b = mul(scratch[right], vec2f(root.x, sign * root.y));
            scratch[left] = a + b;
            scratch[right] = a - b;
        }
        workgroupBarrier();
    }
}

@compute @workgroup_size(128)
fn transform_code(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) lane: u32) {
    let prn = group.x;
    for (var n = lane; n < N; n += LANES) {
        let chip = chips[prn * PRN_LENGTH + n * PRN_LENGTH / N];
        scratch[bit_reverse(n)] = vec2f(f32(chip), 0.0);
    }
    workgroupBarrier();
    fft(lane, 1.0);
    for (var n = lane; n < N; n += LANES) {
        let value = scratch[n];
        code_fft[prn * N + n] = vec2f(value.x, -value.y);
    }
}

@compute @workgroup_size(128)
fn wipe_and_transform(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) lane: u32) {
    let row = group.x;
    let period = group.y;
    let frequency = f32(search.minimum_hz + i32(row) * search.spacing_hz);
    let phase_per_sample = -TAU * frequency / (f32(N) * 1000.0);
    for (var n = lane; n < N; n += LANES) {
        let phase = f32(n) * phase_per_sample;
        scratch[bit_reverse(n)] = mul(samples[period * N + n], vec2f(cos(phase), sin(phase)));
    }
    workgroupBarrier();
    fft(lane, 1.0);
    let base = (row * search.periods + period) * N;
    for (var n = lane; n < N; n += LANES) {
        signal_fft[base + n] = scratch[n];
    }
}

@compute @workgroup_size(128)
fn correlate(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) lane: u32) {
    let prn = group.x;
    let row = group.y;
    let output_base = (prn * search.rows + row) * N;
    for (var period = 0u; period < search.periods; period++) {
        let signal_base = (row * search.periods + period) * N;
        for (var n = lane; n < N; n += LANES) {
            scratch[bit_reverse(n)] = mul(signal_fft[signal_base + n], code_fft[prn * N + n]);
        }
        workgroupBarrier();
        fft(lane, -1.0);
        for (var n = lane; n < N; n += LANES) {
            let value = scratch[n];
            powers[output_base + n] += dot(value, value);
        }
        workgroupBarrier();
    }
}
