# How probe spacing changes GPS time recovery

## Finding

At the same IQ budget, 4.9 ms spacing between short GPS reads resolved more clock ambiguities than 5.0 ms spacing in these files. Across 80 paired initializations, both schedules passed the broad pattern and geometry checks 78 times. The 5.0 ms schedule gave 16 tied maxima. Simply choosing the last maximum gave seven timing errors among those ties. The 4.9 ms schedule produced zero tied maxima in the same experiment.

**The receiver now rejects ties.** That left 78 corrections with 4.9 ms spacing and 62 with 5.0 ms. All retained corrections were within half a millisecond of their timing reference. The 80 order-scrambled controls yielded zero corrections. The result concerns time ambiguity. The change in position error varied with geometry and could go either way.

![Sparse replay and clock ambiguity measurements](../bench/results/burst-study.png)

## Why this can happen

GPS L1 C/A repeats every millisecond. A navigation symbol lasts 20 ms. If samples are exactly 5 ms apart, their centres revisit the same four phases within successive symbols, apart from drift. Two trial clock offsets can assign exactly the same signs to all the samples, even at very high signal strength. A score built from those signs cannot distinguish the offsets. With 4.9 ms spacing, four steps take 19.6 ms. The next group samples 0.4 ms earlier in the symbol. The phases sweep across successive bit boundaries. Each satellite has its own propagation delay, which also affects coverage.

This explains a mechanism for the ties. Probe spacing also changes the noise samples, the RF sections observed and the total span from the first to last probe. The experiment measures the two complete schedules. It does not establish that 4.9 ms is optimal.

## Receiver

1. Read an 8 ms window, acquire healthy PRNs on a 250 Hz grid and refine their Doppler and delay. The local correlator integrates early, prompt and late replicas in blocks up to 250 μs. For each residual frequency, prompt prefix sums test no transition and every possible single sign reversal at a code boundary.
2. Initialize from Doppler and a loose Earth surface constraint. Resolve integer milliseconds relative to a reference satellite so a shared fractional clock error cancels. Fit receiver position and bias at neighboring time shifts and refine the common time using a local quadratic fit to squared range residuals. Reject implausible height, displacement and range residuals. If the cold solution fails with seven or more satellites, test single exclusions.
3. Predict an upcoming 6 s subframe boundary. Read 80 windows of 250 μs each, beginning 136 ms before the nominal preamble arrival computed with 75 ms flight time. Predict the code and carrier separately for each PRN. Form normalized adjacent complex dot products. Their signs retain data transitions while cancelling a constant carrier phase and global polarity.
4. For each integer shift from −80 through +80 ms, predict adjacent sign products for the last two zero bits of word ten and the eight TLM preamble bits. Ignore pairs outside this template. Average the measured similarities multiplied by the expected signs. Require at least 120 pairs, a score above 0.60, more than 0.06 separation from peaks over 4 ms away, an absolute shift below 79 ms, a plausible position solution and a unique maximum within 1e−10. These are engineering thresholds. The score is not a probability or an authenticity check.
5. When accepted, use the correction to select the integer millisecond and solve again with code-derived fractional time. Update the clock offset at each success. On subsequent bursts predict code phase across the sample gap with Doppler, measure the new code and carrier, and smooth the circular delay using trapezoidal Doppler integration. The gain decreases to 1/6. Gaps over 3 s or an unusable local solve trigger a full search. Missing solutions have explicit CSV rows. No previous position is emitted as a new observation.

A single 8 ms window at the start of the real file estimated GPS TOW 41542.250170604 s. The probes selected a −35 ms shift. Refitting gave 41542.214750832 s, about 70 ns earlier than [the recording author's estimate](https://destevez.net/2022/03/timing-sdr-recordings-with-gps/). Both use the same recording, different estimators and an imperfect antenna reference. The difference is an agreement check. The experiment cannot certify 70 ns absolute accuracy.

## One position per second

The input is a seekable, continuous 4 Msps recording. The estimator receives RINEX and approximate GPS time. All 77 planned epochs produced positions with one full search per file. Errors are Euclidean metres in ECEF at each burst start. The first two columns of errors use the same local observations and initial search, with the clock freely estimated at each epoch. The last stage adds the clock check.

| Input | Positions | IQ read / file | Reduction | Local median | Doppler-smoothed median | Final median | Final p95 | Worst |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Recorded antenna | 15/15 | 2.240 / 240 MB | 107.14× | 28.26 | 16.58 | 5.88 | 11.95 | 13.42 |
| Moving simulation | 24/24 | 6.784 / 768 MB | 113.21× | 7.21 | 3.73 | 3.59 | 5.64 | 6.01 |
| Independent static simulation | 38/38 | 2.592 / 303.2 MB | 116.98× | 4.16 | 1.64 | 1.80 | 3.28 | 4.27 |

The reduction divides full capture length by the sum of all requested IQ bytes, including timing probes. Navigation data is external. OS caching, disk read-ahead, seek overhead, power use and receiver wake times are outside this metric. Reading ahead means early fixes can depend on later samples. On the Intel Core i5-13450HX laptop running Windows 11, the first recorded fix took 1,662 ms including probes. Median subsequent processing was 3.26 ms per window. Timers include seeking, decoding and solving, excluding RINEX parsing and process startup. See [individual windows](../bench/results/bursts.csv) and [summary](../bench/results/burst-summary.csv).

## Paired timing study

Each of five files used 16 starting offsets from 0.173003 s in steps of 0.511109 s. The added time-aid offsets cycle through −0.537, −0.0985, +0.113 and +0.7295 s. Each pair reuses one cold solve and the same number and width of reads. The negative control assigns probe k the data from (37k + 13) mod 80 of the staggered plan. The unguarded diagnostic records the final maximum in ascending shift order. Guarded results retain the free solution on rejection.

| File | 4.9 ms accepted | 5.0 ms accepted | 5.0 ms ties | 5.0 ms wrong before tie check |
| --- | ---: | ---: | ---: | ---: |
| Recorded | 14 | 10 | 4 | 1 |
| Moving | 16 | 13 | 3 | 1 |
| Equator | 16 | 16 | 0 | 0 |
| Tokyo simulation | 16 | 11 | 5 | 3 |
| Sydney simulation | 16 | 12 | 4 | 2 |

The two added GPS-SDR-SIM sites tested the fixed probe schedules after the first three files. We developed the tie check after observing the errors. No separate blind validation of the check has been performed. Starts from a file can sample the same preamble. Treat these as repeated measurements of five files, including one real RF environment, with no independence assumption. [Trial log](../bench/results/clock-trials.csv) and [summary](../bench/results/clock-summary.csv)

The real-file median across these single starts fell from 42.01 to 17.72 m, but the two fallbacks were 103.86 and 127.10 m from the reference. The p95 stayed at 109.67 m. The repeated-burst trajectory above benefits from smoothing and a successful initial anchor. On the static equatorial file, the isolated-start median rose from 4.53 to 4.68 m. Strong motion, oscillator changes or subframe prediction error can defeat the sparse checks. Use the continuous receiver when parity, velocity or full tracking diagnostics are needed.

### Reference data

- [Zenodo 6394603](https://zenodo.org/records/6394603) uses the author's rounded antenna ECEF (4840402, −312932, 4128949) m. Compare time to 41542.21475090219 s plus elapsed nominal sample time. The free-running oscillator introduces microsecond drift over these trials. The half-millisecond test is coarse enough for that comparison.
- The moving generator starts at the same ECEF with velocity (17, −22, 5) m/s. Truth advances with nominal sample time. GPS week 2203, TOW 41548 s.
- Independent GPS-SDR-SIM uses the equatorial ECEF (6378137, 0, 0) m and two additional static locations at (35.68°, 139.76°, 50 m) and (−33.86°, 151.21°, 50 m). The validation script compares the logged ECEF to the expected coordinates rounded to 0.1 m before processing. Times are GPS week 2190 at 518428, 527400 and 565200 s respectively. Troposphere is disabled to match this simulator.

## Single snapshots

The one-shot command retains FFT code delays and adds sign-aware Doppler refinement, relative integer rounding, common time refinement and consistency tests. It needs no later probes. These are single windows at file offset zero. Longer windows did not always help. [v0.1.0 results](../bench/results/snapshot-v010.csv) and [v0.2.0 results](../bench/results/snapshot.csv)

| Duration | Recorded v0.1 → v0.2 (m) | Moving v0.1 → v0.2 (m) |
| --- | ---: | ---: |
| 2 ms | no fix → 44.196 | 14.298 → 13.091 |
| 4 ms | 53.041 → 53.587 | 9.702 → 9.660 |
| 8 ms | 35.459 → 36.292 | 6.149 → 6.474 |
| 12 ms | 11.628 → 12.638 | 9.609 → 9.564 |
| 20 ms | 23.555 → 23.915 | 8.963 → 9.153 |

## Reproduction

Use PowerShell 7, Rust, Node 24, Git, Visual Studio C++ tools for the independent simulator, and Python with Matplotlib for figures.

~~~powershell
./bench/simulation-validation.ps1
./bench/snapshot.ps1
./bench/burst-study.ps1
./bench/clock-study.ps1
node bench/burst-metrics.mjs
python bench/plot_bursts.py
~~~

The [prior work review](prior-art.md) documents earlier intermittent tracking, known-bit timing and snapshot positioning. The project contribution is this tested implementation and comparison. Historical priority remains open.
