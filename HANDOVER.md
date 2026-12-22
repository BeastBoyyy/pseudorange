# Pseudorange handover

## v0.2.0 review and verification

Done. [v0.2.0](https://github.com/BeastBoyyy/pseudorange/releases/tag/v0.2.0) was built from c6a2a94. [Release CI](https://github.com/BeastBoyyy/pseudorange/actions/runs/50964959777) passed and the GitHub API reported matching SHA-256 digests and sizes for all five files. The extracted Windows executable reproduced every recorded sparse position. A fresh clone with new downloads reproduced the 5.818 m continuous result and all 15 sparse ECEF values at printed precision. The owner subsequently requested the public repository and a README with direct links to the release.

The paired wall-clock test is ./bench/replay-speed.ps1 -Executable followed by the extracted CLI path. Both runs used the same six-launch order, the first by direct PowerShell commands and the second using the script. Timings varied with machine load. Replacing the fourth second of a local copy with zero samples produced a missing row followed by a new solution on the next burst.

The current sparse receiver and results are described in [the timing study](docs/sparse-timing.md). The earlier milestone record below describes the v0.1.0 release. The updated measurements supersede its tracking and snapshot rows.

- Continuous tracking passed all four pinned one-core throughput cases with unchanged lock counts. Compare bench/results/tracking-speed-v010.csv with tracking-speed.csv. The benchmark command is ./bench/tracking-speed.ps1.
- The CLI bursts command and browser Sparse · 1 Hz mode share the same core. For the recorded file both read 2.240 MB out of 240 MB, recovered 15/15 positions and selected a −35 ms correction. The maximum browser CSV discrepancy from the CLI was 0.000007 m. The continuous CPU and WebGPU browser paths each recovered 14 parity-verified subframes and matched the millimetre-rounded CLI ECEF to 0.000320 m.
- ./bench/burst-study.ps1 produced 77/77 fixes across three files. ./bench/clock-study.ps1 tested 80 starts under three schedules. Both commands run node bench/burst-metrics.mjs. The latter study regenerates Tokyo and Sydney IQ using the pinned external simulator and checks its logged ECEF. The 4.9 ms plan produced 78 usable anchors. The 5 ms control produced 62 after rejecting 16 tied candidates. No shuffled sequence was accepted. The stored trial file includes all rejected cases and the pre-guard timing diagnostic.
- ./bench/snapshot.ps1 and the plot commands below record the isolated windows. The 2 ms recorded case now yields a position 44.196 m from reference. Single-shot accuracy varies and some longer cases worsened slightly. The two fallback cases over 100 m and limits of the timing evidence are in the report. Prior work overlaps the tracking and time-transfer methods, so the project retains a technical report.
- Verified cargo fmt --all --check, cargo clippy --workspace --locked --all-targets --all-features -- -D warnings, cargo test --locked --workspace, native GPU release build, ./build-web.ps1, node tests/wasm-smoke.mjs, node tests/wasm-real-fix.mjs, node tests/web-bursts.mjs and both browser backends of tests/web-real-fix.mjs. The browser setup below also applies to the new test. The sparse browser test checks the CSV, sample counts, mode switch and narrow viewport.
- On a fresh machine run ./bench/simulation-validation.ps1 before the two sparse studies. Regenerate plots with python bench/plot_results.py and python bench/plot_bursts.py in a Matplotlib environment. For packaging, stop the local Vite preview first because Windows locks its native dependencies. The initial v0.2.0 release was staged privately. For future releases use ./publish.ps1 -Public -Tag followed by a new version tag. The flag checks the expected visibility and never changes it. The continuous demo MP4 is retained from the prior release. The new sparse view is shown in docs/media/bursts.png.

## Status

| Milestone | Status |
| --- | --- |
| M0 Workspace and sample reader | Verified locally and in hosted CI. |
| M1 GPS L1 C/A codes | Verified locally |
| M2 Synthetic files | Deterministic fixtures and RINEX-driven streamed capture verified. |
| M3 Acquisition | Verified on known fixtures, independent simulator and recorded IQ. |
| M4 Tracking | Fixed-channel 35 and 45 dB-Hz fixtures and real capture verified. |
| M5 Navigation data | Verified per field, through receiver-shaped timing and against RINEX from a generated capture. |
| M6 Position and velocity | Independent static position and in-house motion benchmarks passed. |
| M7 Real data | Verified against published antenna ECEF position. |
| M8 Speed | Verified with one-logical-processor tracking benchmark. |
| M9 GPU and browser | Native and browser GPU results verified. Browser fix matches the CLI. |
| M10 Snapshots | Verified over 2–20 ms on synthetic IQ and 4–20 ms on recorded IQ. |
| M11 Integrity | Feature-level ROC and delay benchmark and raw TEXBAT slice evidence. |
| M12 Live capture | Deferred per brief |
| M13 Showcase and publishing | Verified documentation, recorded media and private release. |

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

None. The owner requested public visibility after review.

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

The decoder accepts headerless signed I8 and little-endian signed I16 and IEEE float32. It preserves partial frames and the mixer phase between chunks. For real IF, it mixes a zero-extended real stream, so a later channel filter must remove the image. Filtering and resampling are pending. Hosted Actions results are recorded in the release evidence below.

## M1 evidence

- `cargo test -p pseudorange-core --test ca_code --locked` first failed on unresolved imports, then passed all 3 tests once the generator was added.
- The first 10 chips match IS-GPS-200N Table 3-Ia for each PRN from 1 through 32. The generator returns bipolar chips (0 maps to +1, 1 maps to −1). The test checks unit chips, zero-lag autocorrelation, every other periodic autocorrelation lag, and every periodic cross-correlation lag for each distinct pair.
- Final checks passed with `cargo test --workspace --locked` (7 tests), `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and the release WASM build and JavaScript smoke test above.

## M2 fixture evidence

- `cargo test -p pseudorange-sim --test capture --locked -- --nocapture` passed. The test wrote a raw IQ file, fed it to the shared decoder in split frames, and recovered PRN 4 at 71 chips and +1,000 Hz and PRN 22 at 991 chips and −2,000 Hz using direct correlation. The second test covered reproducible noise and invalid inputs.
- `cargo run --locked -p pseudorange-sim -- target/fixtures/m2-demo.iq` wrote 40,000 complex float32 frames at 4 Msps. Create the parent directory first and use a fresh output path.
- `cargo run --locked -p pseudorange -- inspect target/fixtures/m2-demo.iq --format iq-f32 --sample-rate 4000000` verified 40,000 samples, 0.010000000 s and mean power 1.011574891.
- The current fixtures model Gaussian noise and fixed code delay, Doppler and signal power. The later RINEX-driven capture adds geometry, navigation bits and receiver motion.

## M3 CPU acquisition evidence

- `cargo test --locked -p pseudorange-sim --test acquisition -- --nocapture` passed. At 4,001,201 samples/s, the recovered delay errors were +0.016 and −0.048 chips and Doppler errors were +90 and +160 Hz on a 500 Hz search grid.
- `cargo run --locked --release -p pseudorange -- acquire target/fixtures/m2-demo.iq --format iq-f32 --sample-rate 4000000` found PRNs 4 and 22 at 70.962 and 990.983 chips, and +1,000 and −2,000 Hz.
- `cargo run --release --locked -p pseudorange-sim --example noise_acquisition -- 32` reported 0/32 noise files with any positive detection at the default search threshold. See `bench/results/acquisition-noise.csv`. The observed rate in this experiment is 0% with a one-sided 95% binomial upper bound of approximately 8.94%.
- `bench/fetch-recording.ps1` verified the upstream download checksums on the Daniel Estévez CC BY 4.0 GPS capture. `cargo run --locked --release -p pseudorange -- acquire target/datasets/gps-l1-2022-03-27/GPS-L1-2022-03-27.sigmf-data --format iq-i16 --sample-rate 4000000` reported PRNs 12, 32, 25, 31, 11, 22 and 2. This short crop establishes acquisition on recorded RF. It does not independently establish the receiver position or the ground-truth PRN set.
- The CPU implementation uses one radix-2 FFT over the 4,096-bin code grid per input period and Doppler row, then a carrier-wiped circular correlation for each PRN. It sums 1 ms powers to tolerate data transitions. The grid uses linear interpolation. Band-limited downsampling remains pending for high input rates.
- Independent GPS-SDR-SIM comparison is recorded below.

## M4 streaming tracking evidence

- `cargo test --release --locked -p pseudorange-sim --test tracking -- --nocapture` verified no unlocked epochs after the first 500 ms on 2-second seeded fixtures at 35 and 45 dB-Hz. Mean C/N0 errors were −0.26 and +0.06 dB. Mean Doppler was 1,380.00 Hz for the 1,380 Hz fixture. At 45 dB-Hz, all 69 complete checked symbols agreed with truth up to the Costas loop's constant polarity.
- `cargo run --locked --release -p pseudorange -- track target/datasets/gps-l1-2022-03-27/GPS-L1-2022-03-27.sigmf-data --format iq-i16 --sample-rate 4000000 --doppler-step 250` acquired and tracked seven channels. Each produced 14,999 epochs. Lock counts ranged from 14,838 to 14,900 and include pull-in.
- `cargo test --workspace --locked`, `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and the WASM release build passed.
- `Receiver` buffers once for acquisition, then advances all DLL and FLL-assisted Costas PLL channels across subsequent chunks. Each epoch exposes early, prompt, and late IQ, fractional code boundary, Doppler, carrier phase, and lock and C/N0 estimates.

## M5 navigation data evidence

- `cargo test --locked -p pseudorange-core --test lnav` passed four tests for bit synchronization, all single-bit flips in the word fixtures, both Costas polarities, TOW, and week rollover.
- `cargo test --locked -p pseudorange-core --test navigation_parameters` passed two tests for common LNAV and RINEX ephemeris propagation, issue consistency, ionosphere, and almanac fields.
- `cargo run --locked --release -p pseudorange -- decode target/datasets/gps-l1-2022-03-27/GPS-L1-2022-03-27.sigmf-data --format iq-i16 --sample-rate 4000000 --doppler-step 250` decoded 14 parity-verified subframes from seven tracked PRNs. Each yielded subframes 5 and 1 with next-subframe time of week 41,550 and 41,556 s.
- The full over-IQ comparison uses the later moving fixture benchmark.

## M6 position and velocity evidence

- `cargo test --locked -p pseudorange-core --test position -- --nocapture` verified the baseline weighted least squares position and Doppler velocity. The ideal-range test reported 0.002335 m position error and 0.000640 m/s velocity error. This test synthesizes observations directly and exercises the position solver independently of sample processing.
- The solver models broadcast satellite state and clock, relativistic and group delay, Earth rotation, Klobuchar ionosphere, and an approximate troposphere. The CLI accepts optional RINEX for short captures and computes a shared receive epoch from tracked C/A boundaries and LNAV time anchors.
- The independent static and moving simulator statistics are recorded below.

## M7 real-recording evidence

- `./bench/real-fix.ps1` downloaded or verified both inputs, ran the CLI and generated `bench/results/real-fix.csv`. The first benchmark fix used six healthy PRNs and was 5.756 m in 3D from Daniel Estévez's integer-metre reference ECEF antenna coordinates. The reference method is Euclidean distance in ECEF. Tests ran on the Windows machine inventoried above.
- The original estimated ECEF (m) was (4840401.292, −312930.763, 4128943.423). The reference is (4840402, −312932, 4128949). The 15-second capture provided code timing from LNAV. RINEX supplied the satellite ephemerides.


## Completion evidence by milestone

- **M2** `./bench/simulation-validation.ps1` generated and reused a 24 s RINEX-driven moving capture. The simulator streams native float32 IQ from broadcast orbits, code delays, range rates, LNAV data and Gaussian noise. The shorter fixture API also accepts multiple components for echo tests. Both generator paths write numerical files.
- **M3** `cargo test --locked -p pseudorange-sim --test acquisition` checks fractional phases and Doppler against known truth. The independent GPS-SDR-SIM capture at 4 Msps yielded the 12 PRNs listed in its log, plus one cross-correlation candidate. The first 10 ms solve configuration later rejected the extra candidate at the navigation stage. The real capture and the 32-file noise sweep provide separate evidence.
- **M4** `cargo test --release --locked -p pseudorange-sim --test tracking -- --nocapture` checks lock and C/N0 after settling at 35 and 45 dB-Hz and 69 error-free decisions at 45 dB-Hz.
- **M5** `cargo test --locked -p pseudorange-core --test lnav --test navigation_parameters` verifies chained parity, bit phase through constant symbols, rollover and navigation fields. The moving capture decoded over IQ and compared nine recovered satellite ephemeris sets to matching RINEX issues. `bench/results/orbit-motion.csv` reports the propagated ECEF and clock differences at the solution epochs. The validation checks each trajectory epoch against the input RINEX.
- **M6** `./bench/simulation-validation.ps1` reported a 2.362 m median and 6.872 m p95 position error over 35 independent static fixes. Tropospheric correction is disabled for the static run, consistent with the independent simulator. The moving capture gave 0.0402 m/s median and 0.0465 m/s p95 velocity error across eight fixes. Error statistics in `bench/results/simulation-summary.csv` use the configured coordinate and velocity truth.
- **M7** The shared tracking-seed grid changed the final rerun of `./bench/real-fix.ps1` to 5.818 m 3D error. The current result is (4840401.257, −312930.769, 4128943.362) m against the published reference (4840402, −312932, 4128949) m. `bench/results/real-fix.csv` is the current evidence.
- **M8** `./bench/tracking-speed.ps1` pins the child process to one logical processor. At 4 Msps, medians were 2.25× real time with eight channels and 1.56× with twelve. At 8 Msps, the corresponding medians were 1.24× and 0.82×. See `bench/results/tracking-speed.csv` for file and epoch counts.
- **M9** `./bench/native-acquisition.ps1` matched the native CPU and GPU peak tables at printed precision and recorded setup-inclusive medians of 2,177 and 840 ms. `node bench/web-acquisition.mjs` measured browser medians of 2,729 and 275 ms. Chromium runs of `tests/web-real-fix.mjs` with `PSEUDORANGE_BACKEND=cpu` and `gpu` recovered 14 subframes and the same final ECEF to printed precision. `node tests/wasm-real-fix.mjs` verifies the WASM binding directly.
- **M10** `./bench/snapshot.ps1` and `python bench/plot_results.py` produced `bench/results/snapshot.csv` and the accuracy figure. The 2 ms synthesized snapshot fixed at 14.30 m error, and the 2 ms real snapshot yielded no fix. The 12 ms real snapshot gave 11.63 m error.
- **M11** `cargo run --release --locked -p pseudorange-sim --example integrity_bench -- roc` and its `delay` mode generated the ROC and delay tables using receiver feature logs. At the nominal threshold, event rates were 62/64, 64/64 and 64/64 across the three conditions. No clean evaluation epoch crossed the threshold. The `monitor` CLI runs clock, strength, range and Doppler consistency checks beside the receiver. `node bench/fetch-texbat-windows.mjs` and `cargo run --release --locked -p pseudorange-sim --example texbat_shape -- target/datasets/texbat-windows` evaluated raw TEXBAT slices. The peak-shape score distinguished some post-onset windows and no sampled window crossed the nominal alarm threshold. `bench/results/texbat-shape.csv` records the individual results.
- **M12** Live hardware capture is on the roadmap.
- **M13** The repository includes the animated SVG, measured hero and stage GIFs, technical report, citations, license inventory, and the private release script. The prior-art review supports the technical-report route. The rendered media is from a verified browser run and the hero GIF is below 8 MB.

## Build and verification commands

```powershell
cargo fmt --all --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
./build-web.ps1
node tests/wasm-smoke.mjs
./bench/real-fix.ps1
node tests/wasm-real-fix.mjs
./bench/simulation-validation.ps1
./bench/tracking-speed.ps1
./bench/native-acquisition.ps1
./bench/snapshot.ps1
```

For the browser tests, install the test runner into the ignored build tree with `npm install --prefix target/browser-test playwright-core`. Set `PLAYWRIGHT_BROWSERS_PATH` to this checkout's `target/browser-cache` and run `node target/browser-test/node_modules/playwright-core/cli.js install chromium`. Serve the built app with `npm run preview -- --port 4173` from `web`. Then run the browser tests and capture script from the project root. `./bench/encode-showcase.ps1` produces the GIFs and release MP4 from the recorded run.

### Fresh clone and hosted build

- Cloned the committed project into `target/quickstart-932a906f` without reusing a build directory. `cargo test --locked --workspace`, `./bench/real-fix.ps1`, `./build-web.ps1`, the two JavaScript WASM tests and the one-core tracking benchmark passed. `npm run preview` served the rebuilt dashboard on port 4173.
- The separate pinned-core measurement from the clean build is in `bench/results/tracking-speed-clean-build.csv`. Its 4 Msps eight-channel median was 1.721× real time.
- The private GitHub CI run [50883889216](https://github.com/BeastBoyyy/pseudorange/actions/runs/50883889216) passed Rust tests, WASM build and smoke test, and the browser build.

## Done

The [original v0.1.0 release](https://github.com/BeastBoyyy/pseudorange/releases/tag/v0.1.0) contains the Windows x64 executables, web build, CC BY 4.0 sample with IGS navigation data, demo MP4, and SHA-256 manifest. The GitHub release API confirmed that all five asset sizes and digests match the prepared files. Visibility at the time of the original release was PRIVATE.

| Exit evidence | Where to reproduce |
| --- | --- |
| Rust tests, native build, WASM build and browser smoke test | [Hosted CI](https://github.com/BeastBoyyy/pseudorange/actions/runs/50884759632) and the build commands above |
| Independent static fix below 10 m and moving velocity below 0.1 m/s at p95 | `./bench/simulation-validation.ps1` |
| Published-antenna real-data fix and identical CPU/WebGPU browser fix | `./bench/real-fix.ps1` and `node tests/web-real-fix.mjs` |
| Benchmarks and clean clone replication | `bench/results/` and the fresh-clone evidence above |
| Package and release upload | `./publish.ps1` and the release manifest |
| README, report, prior art, and dataset terms | `README.md`, `docs/technical-report.md`, `docs/prior-art.md`, and `THIRD_PARTY.md` |

The final release was checked against the actual app and capture, including a native release archive extraction, executable smoke test and web and sample archive inventories. Remaining evaluation limits are listed in the technical report.

## Post-release review • tracking

Re-ran ./bench/tracking-speed.ps1 on 8f76024 (tracking-speed-v010.csv), then on the half-chip replica table (tracking-speed.csv). The 8 Msps, 12-channel median rose from 0.743× to 1.994× on logical processor mask 1, with identical tracked and locked counts. The table costs 49,104 bytes per channel. Verified all 32 replicas and boundaries via cargo test -p pseudorange-core --lib, the release tracking test and ./bench/real-fix.ps1 (5.818 m again). The clean-build CSV above remains historical v0.1.0 evidence.
