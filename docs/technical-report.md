# Pseudorange technical report

## Scope

Pseudorange processes GPS L1 C/A recordings into acquisition peaks, tracked code boundaries, decoded LNAV subframes, and position, velocity and time. The native CLI and the browser worker share the same Rust receiver. The optional native GPU path and the WebGPU path use the same WGSL acquisition kernels.

## Signal processing

The front end converts headerless integer or floating-point captures to complex samples and optionally removes an intermediate frequency. Acquisition resamples to a regular FFT grid. The wideband decimation path uses a windowed-sinc low-pass filter. For each Doppler trial, a forward FFT and pointwise product against conjugated C/A spectra implement circular code correlation. The receiver sums one-millisecond correlation powers and checks both noise statistics and the separation from the strongest correlation sidelobe.

The delay lock loop uses normalized early-minus-late magnitude. An FLL based on consecutive prompt phase differences assists the Costas PLL during pull-in. The receiver estimates carrier-to-noise density from prompt power moments. Bit synchronization requires recurrent sign changes at a common phase of the 20 ms symbol cycle, which prevents false timing anchors through long constant-bit runs. LNAV decoding checks all chained parity words, resolves broadcast week against an explicit era, and associates each HOW time with the next received subframe boundary. [IS-GPS-200N](https://www.gps.gov/sites/default/files/2025-07/IS-GPS-200N.pdf)

At a common capture sample, the navigator interpolates code time from each satellite's most recent verified boundary. Weighted least squares estimates ECEF position and clock offset. Doppler supplies velocity and clock drift. Broadcast orbit and clock, Sagnac rotation, relativistic correction, group delay, Klobuchar, and a standard-atmosphere troposphere model are applied in double precision. Residual consistency can exclude one satellite when enough redundant measurements remain.

The snapshot path estimates a coarse position from Doppler and an approximate GPS time, tests code-period integer assignments, and refines the common time using post-fit residuals. It assumes a stationary coarse Doppler model and requires usable broadcast ephemerides. [Snapshot positioning formulation](https://www.cambridge.org/core/journals/journal-of-navigation/article/mixedinteger-leastsquares-formulation-of-the-gnss-snapshot-positioning-problem/2F9861F4BF564868D325642D26792FB4)

The continuous tracker precomputes early, prompt and late code replicas at all 2,046 half-chip indices for each channel. It looks up a triplet per sample while retaining the original carrier and code accumulators. At 8 Msps and 12 channels, throughput increased from 0.743× to 1.994× real time in paired runs on one logical processor. The test checks all PRNs at half-chip boundaries and inside the intervals. [Baseline](../bench/results/tracking-speed-v010.csv) and [updated timings](../bench/results/tracking-speed.csv)

Sparse playback adds sign-aware local correlation across disjoint sample windows, Doppler-smoothed delays and a clock check using discontiguous samples of one predicted navigation preamble. The [timing study](sparse-timing.md) reports the design, ablations, timing ambiguities and rejected matches.

## Evaluation

The local test machine uses a Core i5-13450HX and an NVIDIA GeForce RTX 4050 Laptop GPU. The raw inputs remain in the build directory. The scripts in `bench/` record commands, scenario parameters and measured results.

| Experiment | Measured result |
| --- | --- |
| Independent static simulation | 2.362 m median and 6.872 m p95 3D error across 35 fixes, with the troposphere correction disabled to match the generator |
| In-house moving simulation | 0.0402 m/s median and 0.0465 m/s p95 velocity error across eight fixes |
| Real IQ | 5.818 m 3D error for the final RINEX-assisted fix against the author's integer-metre antenna reference |
| One-core tracking | 5.95× real time for eight channels at 4 Msps, median of three timed repetitions |
| Native GPU acquisition | 840 ms median including setup and readback, versus 2,177 ms median on CPU |
| Browser GPU acquisition | 275 ms median, versus 2,729 ms median on CPU/WASM, from three worker launches each |
| Snapshot on synthesized IQ | A 2 ms window yielded 13.09 m 3D error |
| Snapshot on recorded IQ | A 12 ms window yielded 12.64 m 3D error. The 2 ms window yielded 44.20 m. |

Static simulation errors measure Euclidean difference from the input receiver ECEF position. Moving truth is the configured initial ECEF position plus elapsed capture time times the configured velocity. The real measurement uses the coordinate triplet published by the recording author. The identical CLI and browser coordinates at printed precision were verified with the same capture, broadcast orbit file and acquisition spacing. [Results](../bench/results), [Antenna reference](https://destevez.net/2022/03/timing-sdr-recordings-with-gps/)

The integrity monitor checks clock continuity, C/N₀ uniformity, range residuals, Doppler residuals and separated correlation peaks. In the seeded feature-level experiment, the unit threshold flagged 62 of 64 clock discontinuity trials and all 64 trials in each of the other two scenarios. The clean trial windows had zero events above that threshold. The separate TEXBAT check sampled measured RF windows and evaluated only the correlation-shape statistic. At the same operating point, none of the three selected post-onset windows crossed the threshold. Two had higher scores than the five clean or pre-onset windows, and one overlapped the clean measurements. [ROC and delay](../bench/results), [TEXBAT](https://radionavlab.ae.utexas.edu/texbat/)

## Limits

Timing from a short capture can require RINEX aid. The real recording benchmark has one final fix and one rounded reference position. The moving scenario tests one trajectory. The speed figures measure tracking separately from acquisition, decoding and disk I/O. Native GPU timings include driver and pipeline setup, which dominates this small workload. Real data with weak satellite geometry, interference, receiver motion or a poor time estimate can fail the snapshot checks.

The detector measures consistency. Signal authenticity requires independent evidence. The modeled feature logs are stress tests and the TEXBAT slice test is too small for a receiver-level probability of detection claim. The generator makes numerical clean captures and test multipath can be represented by superposing a delayed replica in the short fixture API.

## Related work

The reference projects and publications reviewed for this implementation are recorded in [Prior work](prior-art.md). Build, run and evaluation commands are in [HANDOVER.md](../HANDOVER.md).
