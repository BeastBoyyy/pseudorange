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
