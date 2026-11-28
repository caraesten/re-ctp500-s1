# CTP500 Rust workspace

Transport-agnostic Rust core for the CTP500 and Luck Jingle S1 thermal
printers. Standard ESC/POS construction uses the
[`escpos`](https://crates.io/crates/escpos) crate (MIT); only the vendor glue,
S1 framing, and raw raster packing are local. Full third-party inventory:
[`../README.md`](../README.md).

## Crates

| Crate | Purpose |
|---|---|
| `ctp500` | Core: ESC/POS jobs, raster packing, S1 framing, dithering, status parsing, transport trait |
| `ctp500-ffi` | C ABI (`staticlib` for iOS/macOS, `cdylib` for other hosts) |
| `ctp500-jni` | JNI bridge for Android (`libctp500_jni.so`) |
| `ctp500-cli` | Host CLI: `protocol`, `status`, `text`, `image`, `raster`, `decode-status`, `send` |

## Module map

| Module | Responsibility |
|---|---|
| `device` | Confirmed CTP500 constants: width, BLE UUIDs, SPP UUID, RFCOMM channel |
| `escpos` | CTP500 status/start/end sequences and an in-memory `escpos` driver |
| `job` | Complete text and image jobs built with `escpos::Printer` |
| `raster` | 1-byte-per-pixel images and MSB-first `GS v 0` packing |
| `dither` | Floyd–Steinberg and Atkinson error diffusion |
| `s1` | Luck Jingle status, density, wake, start/stop, feed, and page builder |
| `status` | `RS G 3` ASCII status parsing |
| `transport` | `Transport` trait and synchronous `Printer` session |

The CorePrint APK's proprietary `51 78 …` frames are documented in
[`../CTP500-FINDINGS.md`](../CTP500-FINDINGS.md) but are deliberately not part
of the library: the tested CTP500 firmware ignores them.

## Tests

```bash
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
cargo test --workspace
cargo fmt --check
```

30 tests: 23 in `ctp500`, 7 in `ctp500-ffi`.

## Confirmed protocol

### CTP500

- Status: `1E 47 03` → `HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,` (channel 3 only).
- Init: `1B 40`.
- Text: `ESC a n`, `ESC E n`, `GS ! n`, `ESC d n`, `ESC J n`.
- Start: `1D 49 F0 19`.
- Raster: `1D 76 30 00 xL xH yL yH <MSB-first rows>`; 384 dots = 48 bytes/row.
- End: `0A 0A 0A 9A`.

### S1 / LuckPrinter (Lujiang)

- Status: `10 FF 40`.
- Density: `10 FF 10 00 <0..2>` → `OK`.
- Wake: 12 zero bytes.
- Start: `10 FF F1 03`.
- Raster: `1D 76 30 00 …`; send one full page (255-row blocks cause bands).
- Feed: `1B 4A n`; `PPS1` 80 dots, `DP_S1` 112, H models 144.
- Stop: `10 FF F1 45`. With one full-page raster, `OK`/`AA` may arrive
  before stop, and stop may get no reply. Do not clear the reply buffer between
  the last raster chunk and stop.
- Flow control: `FF03` `01 NN` adds packet credits; `02 LL HH` sets the payload
  limit. `FF01` replies beginning `FF` are printer errors.

The S1 builders live in `crates/ctp500/src/s1.rs` and are exposed as
`ctp500_s1_status_request`, `ctp500_s1_density`, and `ctp500_s1_image_job`.

## Build targets

### iOS

```bash
rustup target add aarch64-apple-ios
cargo build -p ctp500-ffi --release --target aarch64-apple-ios
# output: target/aarch64-apple-ios/release/libctp500.a
```

### macOS

```bash
cargo build -p ctp500-ffi --release --target aarch64-apple-darwin
# output: target/aarch64-apple-darwin/release/libctp500.a
```

### Android

See `../android/README.md` for the full NDK environment. Short version:

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
# set CC_/AR_/CARGO_TARGET_*_LINKER for each target from the NDK
cargo build -p ctp500-jni --release --target aarch64-linux-android
# output: target/aarch64-linux-android/release/libctp500_jni.so
```

## C ABI convention

Every builder follows query-then-fill:

1. Call with `cap = 0` and `out = NULL`; returns `-(required_len)`.
2. Allocate that many bytes and call again; returns bytes written.

Functions: `ctp500_status_request`, `ctp500_status_request_channel`,
`ctp500_encode_text_job`, `ctp500_encode_image_job`,
`ctp500_atkinson`, `ctp500_floyd_steinberg`, `ctp500_parse_status_json`,
`ctp500_s1_status_request`, `ctp500_s1_density`, `ctp500_s1_image_job`,
`ctp500_version`.

See `../apple/Probe/Sources/CTP500.swift` and `../android/CTP500.kt` for wrappers.
