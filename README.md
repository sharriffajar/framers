# framers

Clean-room, zero-dependency, pure-Rust AVFrame, Buffer Pool, and HDR Side Data engine (`util-frame` target).

Dual-licensed under `MIT OR Apache-2.0`.

## Workspace Architecture

| Crate | Purpose | Notes |
| --- | --- | --- |
| `crates/framers-core` | Core frame layouts, COW `BufferRef`, O(1) `BufferPool`, HDR side data & CRC32 codec | `#![forbid(unsafe_code)]`, zero external crates |
| `crates/framers` | Safe Rust API facade and `prelude` | `#![forbid(unsafe_code)]` |
| `crates/framers-capi` | C ABI shared library (`libframers.so.0`) | `cdylib` only, `catch_unwind` and null guards, 19 exported `framers_*` symbols |
| `crates/framers-diff-test` | Invariant tests, pool & side-data benchmarks, 30,000-iter fuzzer, `ffprobe` cross-check | Cleans up `/tmp/framers_diff_test.mp4` |
| `crates/framers-web` | Minimal `wasm32-unknown-unknown` visualizer module | Built to `web/framers_web.wasm` with UI at `web/index.html` |

## Scope

Implemented:
- Video pixel formats: `YUV420P`, `YUV422P`, `YUV444P`, `NV12`, `P010LE`, `RGB24`, `RGBA8`, `RGBAF32`
- Audio sample formats (`U8`, `S16`, `S32`, `F32`, `F64`, planar variants) and layouts (`Mono`, `Stereo`, `Surround51`, `Surround71`, `Custom`)
- Aligned stride and plane offset calculation with overflow checks (`MAX_DIMENSION = 262144`, `MAX_FRAME_BYTES = 1 GiB`) and power-of-two alignment validation (`1..=4096`)
- Copy-on-write refcounted `BufferRef` (`clone_ref()`, `make_writable()`)
- O(1) free-list `BufferPool` with generation-checked handles (rejects double-free, stale handles, cross-pool releases, and OOM past `max_capacity`)
- Structured side data (`SideData` / `SideDataMap`): `MasteringDisplayMetadata` (SMPTE ST 2086), `ContentLightLevel` (CTA-861.3), `DisplayMatrix` (3x3 fixed-point + rotation extraction), `Timecode`, `A53ClosedCaptions`, `IccProfile`, `ColorInfo`, `SphericalMapping`, `UserData`
- Binary wire codec (`FRSD` magic, version 1, IEEE CRC32 trailer) and JSON exporter

Not implemented (out of scope for `util-frame`):
- Hardware surface pools (`VAAPI`, `CUDA`, `D3D11`, `VideoToolbox`)
- Color space conversion or scaling kernels
- Container demuxing/muxing or codec bitstream parsing

## Benchmarks (Release)

Measured with `cargo run --release -p framers-diff-test`:

| Workload | Result |
| --- | --- |
| `BufferPool` (1920x1080 `yuv420p`, 64-byte align, 200,008 acq/rel) | 54.67 M ops/s, 200,000 / 200,008 reuse (100.00% rounded; 8 fresh allocs) |
| `SideDataMap` encode (517-byte 9-entry packet, 50,000 iters) | 186.0 MB/s (377,170 ops/s) |
| `SideDataMap` decode + CRC32 (517-byte packet, 50,000 iters) | 168.3 MB/s (341,344 ops/s) |
| Fuzzing (malformed side data + layout overflow guards) | 30,000 iterations, 5 accepted, 29,995 rejected, 0 panics, 0 hangs |
| `ffprobe` cross-check (`128x128 yuv420p`) | PASS (aligned `total_bytes = 24576`) |

## Build & Verify

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
cargo run --release -p framers-diff-test
cargo build -p framers-web --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/framers_web.wasm web/framers_web.wasm
```

## Artifacts

- Shared library: `target/release/libframers.so` (`SONAME libframers.so.0`, 19 `framers_*` symbols, C header at `crates/framers-capi/include/framers.h`)
- WASM visualizer: `web/framers_web.wasm` (291,622 bytes) + `web/index.html`
