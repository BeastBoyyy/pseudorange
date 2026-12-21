# Third-party materials

The Rust workspace fetches the following crates anonymously from crates.io.
`Cargo.lock` pins their versions and checksums. Each published source archive
carries its license files.

| Package | Version | License reported by Cargo |
| --- | --- | --- |
| [wasm-bindgen](https://crates.io/crates/wasm-bindgen) and its macro, macro-support and shared crates | 0.2.130 | MIT OR Apache-2.0 |
| [bumpalo](https://crates.io/crates/bumpalo) | 3.20.4 | MIT OR Apache-2.0 |
| [cfg-if](https://crates.io/crates/cfg-if) | 1.0.5 | MIT OR Apache-2.0 |
| [proc-macro2](https://crates.io/crates/proc-macro2) | 1.0.107 | MIT OR Apache-2.0 |
| [quote](https://crates.io/crates/quote) | 1.0.47 | MIT OR Apache-2.0 |
| [rustversion](https://crates.io/crates/rustversion) | 1.0.23 | MIT OR Apache-2.0 |
| [syn](https://crates.io/crates/syn) | 3.0.10 | MIT OR Apache-2.0 |
| [unicode-ident](https://crates.io/crates/unicode-ident) | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |

Local bindgen smoke testing uses the [wasm-bindgen 0.2.130 release](https://github.com/wasm-bindgen/wasm-bindgen/releases/tag/0.2.130)
downloaded anonymously and checked against GitHub's published asset digest. This
tool and its included license files are kept in the ignored build directory.

The CI workflow references [actions/checkout](https://github.com/actions/checkout)
at v6 under the MIT license.

There are no external capture datasets in the repository.

[IS-GPS-200N](https://www.gps.gov/sites/default/files/2025-07/IS-GPS-200N.pdf),
§3.2.1.3 and Table 3-Ia supply the GPS L1 C/A register phase selections and
the first-ten-chip reference values for PRNs 1–32. The specification is
approved for public release with unlimited distribution. The implementation
is original and the specification PDF is fetched anonymously as a reference.

## Capture datasets

- Daniel Estévez, [Recording of GPS L1 signals](https://doi.org/10.5281/zenodo.6394603), 2022. [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). `bench/fetch-recording.ps1` downloads the original anonymous Zenodo objects and verifies their published file checksums. The data is kept outside Git.

- IGS daily merged broadcast ephemeris for 2022-03-27, [BKG archive download](https://igs.bkg.bund.de/root_ftp/IGS/BRDC/2022/086/BRDC00IGS_R_20220860000_01D_MN.rnx.gz).
  The [IGS open data policy](https://www.igs.org/why-join-the-igs/) permits unrestricted use.
  `bench/fetch-ephemeris.ps1` fetches it anonymously, verifies the tested archive checksum, and extracts it outside Git.
- The reference antenna ECEF position is published in Daniel Estévez's
  [Timing SDR recordings with GPS](https://destevez.net/2022/03/timing-sdr-recordings-with-gps/).
- [RINEX 3.05](https://files.igs.org/pub/data/format/rinex305.pdf) is the navigation record reference for the RINEX reader.


## Simulators, map and build tools

- Takuji Ebinuma's [GPS-SDR-SIM](https://github.com/osqzss/gps-sdr-sim) is MIT licensed. The simulation benchmark builds revision `28ca29a6719475195e3aabd5930c4ed02d67190f` from its anonymous GitHub archive in `target/external`, preserving the upstream license file and sample navigation input there. Its generated comparison files are local bench inputs.
- University of Texas [TEXBAT](https://radionavlab.ae.utexas.edu/texbat/) is used under the published research-use terms. A bench script fetches short windows anonymously from the official archive using HTTP ranges and stores them outside Git and release packages.
- The web map contains Natural Earth's [110m land GeoJSON](https://github.com/nvkelso/natural-earth-vector/blob/master/geojson/ne_110m_land.geojson), fetched anonymously from the public repository. The data is in the public domain. [Natural Earth terms](https://www.naturalearthdata.com/about/terms-of-use/)
- The optional native build uses [wgpu](https://crates.io/crates/wgpu) 27.0.1 and [pollster](https://crates.io/crates/pollster) 0.4.0, both dual-licensed MIT or Apache-2.0. Cargo retrieves their locked transitive dependencies from crates.io. Release bundles include their available license and notice files and a generated registry inventory.
- The browser build uses [Vite](https://www.npmjs.com/package/vite) 8.4.5 under MIT, [TypeScript](https://www.npmjs.com/package/typescript) 6.0.3 under Apache-2.0, and [WebGPU Types](https://www.npmjs.com/package/@webgpu/types) 0.1.74 under BSD-3-Clause. The anonymous npm downloads are pinned in `web/package-lock.json`. The release web package includes Vite's license text.
- CI references the MIT-licensed [setup-node v6 action](https://github.com/actions/setup-node). Local browser verification uses [Playwright Core](https://www.npmjs.com/package/playwright-core) under Apache-2.0 and its anonymously downloadable Chromium test build kept under `target`.
- Benchmark plots use [Matplotlib](https://pypi.org/project/matplotlib/) 3.11.2, fetched anonymously into an isolated Python environment. Plots and showcase video are generated locally. FFmpeg is a local build tool and is excluded from the release.
