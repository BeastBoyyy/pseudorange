# Pseudorange handover

## Status

| Milestone | Status |
| --- | --- |
| M0 Workspace and sample reader | Locally verified. Hosted CI pending. |
| M1 GPS L1 C/A codes | Verified locally |
| M2 Synthetic files | Fixed-channel raw capture and direct correlator verified. RINEX simulation pending. |
| M3–M11 | Pending |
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

## Next milestone

Implement CPU acquisition and compare its output against the direct reference and noise-only fixtures.
