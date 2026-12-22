<img src="docs/media/banner.svg" alt="Pseudorange — GPS L1 C/A software receiver" width="100%">

[![CI](https://github.com/BeastBoyyy/pseudorange/actions/workflows/ci.yml/badge.svg)](https://github.com/BeastBoyyy/pseudorange/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Pseudorange is a GPS L1 C/A software receiver that recovers position, velocity, and time from raw IQ or real IF captures.

The satellites arrive below the noise floor. The receiver searches code phase and Doppler, tracks the recovered signals through navigation bit transitions, checks transmitted parity, and solves position from satellite orbit and timing information. The CLI and browser run the same Rust receiver, with optional GPU acquisition in native and browser builds.

![Real recording through acquisition, tracking, navigation and position](docs/media/receiver.gif)

## Sparse replay

The new **Sparse · 1 Hz** mode recovered 15 positions from a 15-second GPS recording while reading **2.24 MB of 240 MB** of IQ. Median 3D error was **5.88 m** against the published antenna reference. This is a 107.14× reduction in IQ bytes requested by the application. It requires RINEX, approximate time and random access to a continuous recording. It can read ahead.

The receiver takes 8 ms per second and 80 additional quarter-millisecond probes around one predicted navigation preamble. In a paired experiment, a small change in probe spacing removed tied timing scores across the tested windows. The plotted errors include the effects of both Doppler smoothing and clock correction. [Study, controls and limitations](docs/sparse-timing.md)

![Measured sparse fixes and timing ambiguities](bench/results/burst-study.png)

## Quickstart on Windows

Install Rust with rustup, Node.js 24, and Git. The capture and ephemeris download anonymously. From a PowerShell 7 prompt run these commands in a clone of the repository.

```powershell
cargo test --locked --workspace
./bench/real-fix.ps1
```

The second command downloads the recorded GPS L1 file and the matching broadcast ephemerides, runs the CLI, and compares the final fix with the published antenna position. The fixture can be reused in the browser.

```powershell
./build-web.ps1
Push-Location web
npm run preview
```

Open `http://127.0.0.1:4173`. Drop `target/datasets/gps-l1-2022-03-27/GPS-L1-2022-03-27.sigmf-data`, choose the `.rnx` file from the same directory, use IQ int16 at 4,000,000 Hz with GPS week 2203, and process the capture.

For a sparse trajectory, select **Sparse · 1 Hz**, supply the same two files, set week 2203 and start GPS TOW 41542.2, then process and choose **Save CSV**. Toggle the amber trace to compare the position before clock correction. The CLI equivalent follows.

~~~powershell
$iq = Get-Item target/datasets/gps-l1-2022-03-27/*.sigmf-data
$nav = Get-Item target/datasets/gps-l1-2022-03-27/*.rnx
cargo run --release --locked -p pseudorange -- bursts $iq.FullName --nav $nav.FullName --format iq-i16 --sample-rate 4000000 --gps-week 2203 --gps-tow 41542.2 --periods 8 --doppler-step 250 --interval-ms 1000 > trajectory.csv
~~~

![Sparse receiver with real trajectory, sample counts and timing score](docs/media/bursts.png)

For a small synthetic acquisition example, create a fresh output file and inspect its peaks.

```powershell
New-Item -ItemType Directory -Force target/fixtures | Out-Null
cargo run --locked -p pseudorange-sim -- target/fixtures/demo.iq
cargo run --release --locked -p pseudorange -- acquire target/fixtures/demo.iq --format iq-f32 --sample-rate 4000000
```

## Receiver stages

```mermaid
flowchart LR
  A[Raw IQ or IF] --> B[Mixer and resampling]
  B --> C[CPU or GPU FFT acquisition]
  C --> D[DLL and FLL-assisted PLL]
  D --> E[LNAV bit sync and parity]
  E --> F[Code time and Doppler]
  F --> G[Position velocity and time]
  F --> H[Integrity checks]
```

| Acquisition | Tracking |
| --- | --- |
| ![Measured acquisition surface](docs/media/acquisition.gif) | ![Prompt and early late tracking](docs/media/tracking.gif) |
| **LNAV** | **Position** |
| ![Parity-verified subframes](docs/media/navigation.gif) | ![Real capture position fix](docs/media/position.gif) |

## Measured results

Measurements below use an Intel Core i5-13450HX and NVIDIA GeForce RTX 4050 Laptop GPU on Windows 11. [Benchmarks and replication commands](HANDOVER.md)

| Measurement | Result |
| --- | --- |
| Real capture final ECEF error | 5.818 m |
| Independent static simulation 3D error | 2.362 m median, 6.872 m p95 |
| Simulated moving receiver velocity error | 0.0402 m/s median, 0.0465 m/s p95 |
| 4 Msps tracking on one logical processor | 5.95× at 8 channels, 3.95× at 12 channels |
| 8 Msps tracking on one logical processor | 2.81× at 8 channels, 1.99× at 12 channels |
| Native acquisition | 2,177 ms CPU, 840 ms GPU median |
| Browser acquisition | 2,729 ms WASM CPU, 275 ms WebGPU median |
| Noise-only acquisition | 0/32 test files declared a detection |

![Snapshot error versus capture length](bench/results/snapshot.png)

![Integrity monitor ROC on simulated receiver observables](bench/results/integrity-roc.png)

The feature-level integrity evaluation includes clock discontinuity, range and Doppler faults, and secondary-peak overlap. A small raw TEXBAT slice evaluation exercises the peak shape statistic as a separate experiment. [Technical report](docs/technical-report.md)

## Limits

- GPS L1 C/A PRNs 1–32 and headerless captures are supported. Receiver timing, sample format, IF, and sample rate must match the file.
- Short captures can need a navigation file. The first 2 ms produced 44.20 m error on recorded IQ and 13.09 m on synthetic motion. Some longer single snapshots regressed slightly from v0.1.0. [Paired table](docs/sparse-timing.md#single-snapshots)
- Sparse validation covers one real antenna and short synthetic captures. Starting later can worsen the result. The timing check declined two real starts, and their fallback errors exceeded 100 m. Timing results do not establish positioning accuracy at other sites.
- Integrity scores flag inconsistent observations. A clean score provides no assurance of signal authenticity.
- WebGPU requires an adapter with at least 32 KiB of compute workgroup memory.

## Roadmap

GPS L5 and Galileo E1, multipath mitigation, and live SDR capture.

## Prior work and credits

The receiver follows IS-GPS-200N and the RINEX broadcast navigation format. The evaluation uses independent GPS-SDR-SIM captures, Daniel Estévez's recorded IQ, IGS ephemerides, and UT Austin's TEXBAT. The dashboard map uses Natural Earth. [Prior work](docs/prior-art.md), [Third-party materials](THIRD_PARTY.md)

## License and citation

MIT for the project source. [License](LICENSE), [Citation metadata](CITATION.cff)
