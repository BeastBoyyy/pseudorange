# Pseudorange handover

## Status

| Milestone | Status |
| --- | --- |
| M0 Workspace and sample reader | Locally verified. Hosted CI pending. |
| M1 GPS L1 C/A codes | Verified locally |
| M2 Synthetic files | Fixed-channel raw capture and direct correlator verified. RINEX simulation pending. |
| M3 Acquisition | CPU FFT verified on in-house fixture and real IQ. Independent simulator and broader sweeps pending. |
| M4 Tracking | Fixed-channel 35 and 45 dB-Hz fixtures and real capture verified. |
| M5 Navigation data | LNAV decoding on RF and quantized ephemeris tests verified. Full simulator comparison pending. |
| M6 Position and velocity | Solver and RINEX-assisted fix verified. Independent simulator accuracy and motion benchmarks pending. |
| M7 Real data | Verified against published antenna ECEF position. |
| M8–M11 | Pending |
| M12 Live capture | Deferred per brief |
| M13 Showcase and publishing | Pending |

## Machine inventory

- Windows 11 Home Single Language, build 26300, x86-64.
- Intel Core i5-13450HX, 10 physical cores and 16 logical processors.
- NVIDIA GeForce RTX 4050 Laptop GPU, driver 621.14 (Windows driver 32.0.16.2114). `nvidia-smi` reports 6141 MiB.
- rustup 1.29.3, cargo 1.100.1, rustc 1.100.1. Installed `x86_64-pc-windows-msvc` and `wasm32-unknown-unknown`.
- Node 24.14.1, npm 11.11.0. The system npm wrapper printed path diagnostics but returned its version.
- Python 3.12.10, Git 2.55.0.windows.2, GitHub CLI 2.96.0, FFmpeg 9.0.2, winget 1.30.320.
- `wasm-pack` and `wasm-bindgen` CLI were absent at inventory.
- Project initialized at `D:\Projects\pseudorange` on branch `main`.

## Waiting on the owner

None for the current milestone.

## M0 evidence

- `cargo test -p pseudorange-core --test samples` initially failed with E0583 for the missing sample decoder.
- `cargo test --workspace --locked` passed 4 sample tests. They cover the six raw formats, byte boundaries, signed IF mixing, and invalid metadata and sample data.
- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings` passed.
- `cargo build -p pseudorange-wasm --target wasm32-unknown-unknown --release --locked` succeeded.
- Downloaded the matching wasm-bindgen 0.2.130 CLI into `target/tools` and verified its SHA-256 against the release metadata. With the tool on the command path, run `wasm-bindgen --target web --out-dir target/wasm-web target/wasm32-unknown-unknown/release/pseudorange_wasm.wasm`, then `node tests/wasm-smoke.mjs`. It printed “WASM decoded two split IQ frames and rejected malformed input.”
- The CLI reported 2 samples at 4 MHz, a duration of 0.000000500 s, and mean power 0.781250000. The truncated fixture exited with status 1 and reported an incomplete sample. Both fixtures were created and tested with these PowerShell commands.

```powershell
New-Item -ItemType Directory -Path target/fixtures -Force | Out-Null
[IO.File]::WriteAllBytes((Join-Path $PWD 'target/fixtures/smoke iq.bin'), [byte[]](128, 64, 32, 192))
[IO.File]::WriteAllBytes((Join-Path $PWD 'target/fixtures/truncated.bin'), [byte[]](128))
cargo run --locked -p pseudorange -- inspect 'target/fixtures/smoke iq.bin' --format iq-i8 --sample-rate 4000000
cargo run --locked -p pseudorange -- inspect 'target/fixtures/truncated.bin' --format iq-i8 --sample-rate 4000000
```

The decoder accepts headerless signed I8 and little-endian signed I16 and IEEE float32. It preserves partial frames and the mixer phase between chunks. For real IF, it mixes a zero-extended real stream, so a later channel filter must remove the image. Filtering and resampling are pending. GitHub Actions is configured and has yet to run because the repository is local.

## M1 evidence

- `cargo test -p pseudorange-core --test ca_code --locked` first failed on unresolved imports, then passed all 3 tests once the generator was added.
- The first 10 chips match IS-GPS-200N Table 3-Ia for each PRN from 1 through 32. The generator returns bipolar chips (0 maps to +1, 1 maps to −1). The test checks unit chips, zero-lag autocorrelation, every other periodic autocorrelation lag, and every periodic cross-correlation lag for each distinct pair.
- Final checks passed with `cargo test --workspace --locked` (7 tests), `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and the release WASM build and JavaScript smoke test above.

## M2 fixture evidence

- `cargo test -p pseudorange-sim --test capture --locked -- --nocapture` passed. The test wrote a raw IQ file, fed it to the shared decoder in split frames, and recovered PRN 4 at 71 chips and +1,000 Hz and PRN 22 at 991 chips and −2,000 Hz using direct correlation. The second test covered reproducible noise and invalid inputs.
- `cargo run --locked -p pseudorange-sim -- target/fixtures/m2-demo.iq` wrote 40,000 complex float32 frames at 4 Msps. Create the parent directory first and use a fresh output path.
- `cargo run --locked -p pseudorange -- inspect target/fixtures/m2-demo.iq --format iq-f32 --sample-rate 4000000` verified 40,000 samples, 0.010000000 s and mean power 1.011574891.
- The current fixtures model Gaussian noise and fixed code delay, Doppler and signal power. RINEX geometry, navigation bits and receiver trajectory remain pending.

## M3 CPU acquisition evidence

- `cargo test --locked -p pseudorange-sim --test acquisition -- --nocapture` passed. At 4,001,201 samples/s, the recovered delay errors were +0.016 and −0.048 chips and Doppler errors were +90 and +160 Hz on a 500 Hz search grid.
- `cargo run --locked --release -p pseudorange -- acquire target/fixtures/m2-demo.iq --format iq-f32 --sample-rate 4000000` found PRNs 4 and 22 at 70.962 and 990.983 chips, and +1,000 and −2,000 Hz.
- `cargo run --release --locked -p pseudorange-sim --example noise_acquisition -- 32` reported 0/32 noise files with any positive detection at the default search threshold. See `bench/results/acquisition-noise.csv`. The observed rate in this experiment is 0% with a one-sided 95% binomial upper bound of approximately 8.94%.
- `bench/fetch-recording.ps1` verified the upstream download checksums on the Daniel Estévez CC BY 4.0 GPS capture. `cargo run --locked --release -p pseudorange -- acquire target/datasets/gps-l1-2022-03-27/GPS-L1-2022-03-27.sigmf-data --format iq-i16 --sample-rate 4000000` reported PRNs 12, 32, 25, 31, 11, 22 and 2. This short crop establishes acquisition on recorded RF. It does not independently establish the receiver position or the ground-truth PRN set.
- The CPU implementation uses one radix-2 FFT over the 4,096-bin code grid per input period and Doppler row, then a carrier-wiped circular correlation for each PRN. It sums 1 ms powers to tolerate data transitions. The grid uses linear interpolation. Band-limited downsampling remains pending for high input rates.
- Independent gps-sdr-sim comparison is still pending.

## M4 streaming tracking evidence

- `cargo test --release --locked -p pseudorange-sim --test tracking -- --nocapture` verified no unlocked epochs after the first 500 ms on 2-second seeded fixtures at 35 and 45 dB-Hz. Mean C/N0 errors were −0.26 and +0.06 dB. Mean Doppler was 1,380.00 Hz for the 1,380 Hz fixture. At 45 dB-Hz, all 69 complete checked symbols agreed with truth up to the Costas loop's constant polarity.
- `cargo run --locked --release -p pseudorange -- track target/datasets/gps-l1-2022-03-27/GPS-L1-2022-03-27.sigmf-data --format iq-i16 --sample-rate 4000000 --doppler-step 250` acquired and tracked seven channels. Each produced 14,999 epochs. Lock counts ranged from 14,838 to 14,900 and include pull-in.
- `cargo test --workspace --locked`, `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and the WASM release build passed.
- `Receiver` buffers once for acquisition, then advances all DLL and FLL-assisted Costas PLL channels across subsequent chunks. Each epoch exposes early, prompt, and late IQ, fractional code boundary, Doppler, carrier phase, and lock and C/N0 estimates.

## M5 navigation data evidence

- `cargo test --locked -p pseudorange-core --test lnav` passed four tests for bit synchronization, all single-bit flips in the word fixtures, both Costas polarities, TOW, and week rollover.
- `cargo test --locked -p pseudorange-core --test navigation_parameters` passed two tests for common LNAV and RINEX ephemeris propagation, issue consistency, ionosphere, and almanac fields.
- `cargo run --locked --release -p pseudorange -- decode target/datasets/gps-l1-2022-03-27/GPS-L1-2022-03-27.sigmf-data --format iq-i16 --sample-rate 4000000 --doppler-step 250` decoded 14 parity-verified subframes from seven tracked PRNs. Each yielded subframes 5 and 1 with next-subframe time of week 41,550 and 41,556 s.
- A longer simulated capture is still needed for the full over-IQ comparison of LNAV subframes 1–3 against the input RINEX.

## M6 position and velocity evidence

- `cargo test --locked -p pseudorange-core --test position -- --nocapture` verified the baseline weighted least squares position and Doppler velocity. The ideal-range test reported 0.002335 m position error and 0.000640 m/s velocity error. This test synthesizes observations directly and exercises the position solver independently of sample processing.
- The solver models broadcast satellite state and clock, relativistic and group delay, Earth rotation, Klobuchar ionosphere, and an approximate troposphere. The CLI accepts optional RINEX for short captures and computes a shared receive epoch from tracked C/A boundaries and LNAV time anchors.
- Independent static and moving simulator captures and their error statistics remain pending.

## M7 real-recording evidence

- `./bench/real-fix.ps1` downloaded or verified both inputs, ran the CLI and generated `bench/results/real-fix.csv`. The single final fix used six healthy PRNs and was 5.756 m in 3D from Daniel Estévez's integer-metre reference ECEF antenna coordinates. The reference method is Euclidean distance in ECEF. Tests ran on the Windows machine inventoried above.
- Estimated ECEF (m) was (4840401.292, −312930.763, 4128943.423). The reference is (4840402, −312932, 4128949). The 15-second capture provided code timing from LNAV. RINEX supplied the satellite ephemerides.

## Next milestone

Benchmark tracking throughput and get the WASM receiver to the same real-data fix as the CLI. Complete the independent generator comparison and full RINEX-driven simulation.
