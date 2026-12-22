# Prior work

The December 2026 review covered software GPS receivers, browser-hosted GNSS interfaces, GPU acquisition, short-capture positioning, and integrity tests. The search included GPS L1 C/A software receiver, GNSS browser WebAssembly, WebGPU GNSS acquisition, Doppler coarse-time navigation, and TEXBAT defensive evaluation.

- Borre, Akos, Bertelsen, Rinder and Jensen provide an end-to-end MATLAB receiver and recordings. [A Software-Defined GPS and Galileo Receiver](https://link.springer.com/book/10.1007/978-0-8176-4540-3)
- GNSS-SDR implements configurable signal processing blocks and position solutions for several constellations in C++. [GNSS-SDR architecture](https://gnss-sdr.org/docs/overview/)
- Gypsum implements a Python GPS receiver with a browser dashboard. [Gypsum](https://github.com/codyd51/gypsum)
- Pocket SDR implements multi-constellation receivers and acquisition tools. Version 0.20 introduced a browser UI controlling a real-time receiver. [Pocket SDR](https://github.com/tomojitakasu/PocketSDR)
- SyDR focuses on GNSS receiver algorithm benchmarking in Python. [SyDR](https://github.com/aproposorg/sydr)
- FastFix and later snapshot work use millisecond code phase and external orbital information. The research literature includes coarse-time navigation, Doppler initialization and mixed-integer methods. [FastFix](https://github.com/elec-otago/fastfix), [Snapshot positioning formulation](https://www.cambridge.org/core/journals/journal-of-navigation/article/mixedinteger-leastsquares-formulation-of-the-gnss-snapshot-positioning-problem/2F9861F4BF564868D325642D26792FB4)
- GPS-SDR-SIM produces baseband files from RINEX for receiver validation. Pseudorange uses its archived implementation in an independent static benchmark. [GPS-SDR-SIM](https://github.com/osqzss/gps-sdr-sim)
- TEXBAT supplies labeled data for finite-window and sequential receiver integrity experiments. [Texas Spoofing Test Battery](https://radionavlab.ae.utexas.edu/texbat/)
- The comparison also surfaced a Rust GNSS receiver with published results on some of the same real recordings. [gnss-rcv dataset notes](https://github.com/mx4/gnss-rcv/blob/main/docs/datasets.md)

The original implementation work here brings streaming Rust, WASM and WGSL together for reproducible GPS L1 C/A experiments. The recorded measurements establish the behavior of this implementation. The technical report records this implementation and its measured behavior. Novelty remains unestablished.

## Sparse timing follow-up • December 2026

Searches combined GPS and GNSS with intermittent signal tracking, snapshot multi-epoch positioning, code and Doppler prediction, time ambiguity, navigation bit transitions, known bits, preamble timing, duty cycling, stroboscopic sampling and sparse clock recovery. The search covered paper and patent results. Related work substantially overlaps the ingredients.

- Bellad, Petovello and Lachapelle studied code and Doppler prediction through sleep intervals and position errors in intermittent GNSS tracking. [Tracking and position errors in GNSS receivers with intermittent signal tracking](https://doi.org/10.1002/navi.133)
- The [mixed-integer snapshot positioning formulation](https://www.cambridge.org/core/journals/journal-of-navigation/article/mixedinteger-leastsquares-formulation-of-the-gnss-snapshot-positioning-problem/2F9861F4BF564868D325642D26792FB4) covers ambiguous code phases, inaccurate receiver time and external orbital data.
- [US6944540, Time determination in satellite positioning system receivers and methods therefor](https://patents.google.com/patent/US6944540/en) discusses known bit patterns, the preamble with two preceding zeros, and multi-satellite time confirmation. [ESA Navipedia](https://gssc.esa.int/navipedia/index.php/Data_Demodulation_and_Processing) describes synchronization from transitions. [IS-GPS-200N](https://archive.gps.gov/technical/icwg/IS-GPS-200N.pdf) defines the LNAV format.
- Daniel Estévez independently estimated the [start time of the recorded GPS file](https://destevez.net/2022/03/timing-sdr-recordings-with-gps/) and published the antenna coordinates. The timestamp is a comparison against another estimate from the same signal.

The [paired experiment](sparse-timing.md) asks a narrower question about the spacing of short reads in this implementation. We did not locate that exact comparison in the reviewed results. Search coverage is incomplete and cannot establish priority. This remains an engineering report and reproducible finding.
