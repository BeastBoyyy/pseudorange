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
