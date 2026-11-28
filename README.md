# CTP500 / S1 thermal printer toolkit

A transport-agnostic thermal-printer protocol core written in Rust, with native
iOS/macOS and Android wrappers. It prints photos to two 384-dot Bluetooth
printers:

- **CTP500 / CorePrint** — an ISSC/BM70 transparent BLE UART that speaks an adjacent language to ESC/POS.
- **Luck Jingle S1** (`DP_S1_…`) — a LuckPrinter-family device with the
  `10 FF …` control framing and ESC/POS `GS v 0` raster data.

The repository contains the protocol library, a debug CLI, a SwiftUI iPhone app,
an iOS BLE probe, a macOS serial example, and Android Kotlin/JNI bindings.
Live behavior is documented in [`CTP500-FINDINGS.md`](CTP500-FINDINGS.md).

## What is confirmed

| Behavior | Evidence |
|---|---|
| CTP500 BLE carries ESC/POS over the ISSC/BM70 UART | confirmed on hardware |
| CTP500 status is `1E 47 03` (`RS G 3`), answered on channel 3 only | confirmed on hardware |
| CTP500 prints `GS v 0` raster jobs (`1D 76 30 00 …`) | confirmed on hardware |
| CTP500 text framing is accepted but has not physically printed | raster-only app |
| S1 BLE write path is service `FF00`, characteristic `FF02` | confirmed on hardware |
| S1 protocol replies arrive on `FF01` (`OK`, `AA`, error bytes) | live `OK`/`AA`; error bytes from reference |
| S1 `FF03` is credit/packet flow control, not a status channel | confirmed on hardware |
| S1 prints `GS v 0` raster pages with `10 FF 10 00 n` density | live `OK`; bytes from reference source |
| S1 start/stop are `10 FF F1 03` / `10 FF F1 45`; completion is `OK` or `AA` | reference source + live `AA` |
| S1 completion may arrive before stop; stop itself may get no reply | `s1print` field notes + reply ordering |
| S1 pages must be one full-page raster, not 255-row blocks | live blank-band comparison + reference |
| S1 `FF xx` replies mean paper/cover/heat/battery errors and abort the job | vendor SDK + `s1print` field notes |

## How it works

```text
PhotosPicker / UIImage
        │
        ▼
 normalize orientation, resize to 384 dots wide
        │
        ▼
 contrast adjustment → Floyd–Steinberg or Atkinson dither
        │                         (Rust, through the C ABI)
        ▼
 one-byte-per-pixel monochrome bitmap
        │
        ▼
 Rust job builder selects the printer family
        │
        ├── CTP500: ESC @ → 1D 49 F0 19 → GS v 0 → feed → 0A 0A 0A 9A
        └── S1:     density → wake → 10 FF F1 03 → GS v 0 → feed → 10 FF F1 45
        │
        ▼
 CoreBluetooth writes chunks serially, with response, and waits for completion
```

The Rust core owns byte construction and status parsing. Platform code owns
Bluetooth discovery and transport. The iOS app uses CoreBluetooth; Android uses
classic SPP RFCOMM; macOS uses a POSIX serial node. The same Rust builders are
reachable from Swift through a C ABI and from Kotlin through JNI.

### CTP500 session

```text
1E 47 03                         status request; replies with ASCII
1B 40                            initialize
1D 49 F0 19                      vendor start-of-print
1D 76 30 00 30 00 hL hH rows     GS v 0 raster, 48 bytes per row, MSB-first
1B 64 n                          feed n lines
0A 0A 0A 9A                      vendor end-of-print
```

The tested unit reports:

```text
HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,
```

### S1 session

```text
10 FF 10 00 0/1/2                density: light / medium / dark
00 × 12                          wake
10 FF F1 03                      start
1D 76 30 00 30 00 hL hH rows     one full-page GS v 0 raster
1B 4A 70                         final feed (112 dots on DP_S1)
10 FF F1 45                      stop; OK/AA may already have arrived
```

The app sends the whole page, discards earlier body replies just before the
last raster chunk, then accepts `OK` or a lone `AA` from that point through the
stop command. With one full-page raster the printer can acknowledge before
stop, and stop itself may get no reply, so the app does not require a post-stop
reply. The density acknowledgement is not treated as print completion.

`FF03` notifications are decoded as flow control: `01 NN` adds packet credits
and `02 LL HH` sets the payload limit. The app uses the announced packet limit
for BLE chunk sizing. `FF01` replies beginning `FF` abort the job (out of paper,
cover open, overheated, low battery).

## Repository layout

| Path | Contents |
|---|---|
| `rust/crates/ctp500/` | protocol core: ESC/POS, raster packing, dithering, S1 framing, status parsing, transport trait |
| `rust/crates/ctp500-ffi/` | C ABI used by Swift; builds `libctp500.a` and `libctp500.so` |
| `rust/crates/ctp500-jni/` | JNI bridge for Android (`libctp500_jni.so`) |
| `rust/crates/ctp500-cli/` | host CLI: `protocol`, `status`, `text`, `image`, `raster`, `decode-status`, `send` |
| `apple/ImagePrint/` | SwiftUI photo → dither → print app |
| `apple/Probe/` | iOS BLE diagnostic probe for confirmed status/raster commands |
| `apple/CTP500Kit/` | macOS Swift wrapper and POSIX serial transport |
| `android/` | Kotlin bindings and classic SPP transport |
| `reverse-engineering/` | local-only APKs, decompiled sources, and REA output; **gitignored** |
| `CTP500-FINDINGS.md` | byte-level evidence, live logs, and confirmed/unverified matrix |

The CorePrint APK's proprietary `51 78 …` protocol is documented in the findings
for historical reference. The tested firmware ignores it, so it is **not** part
of the shipping Rust library. APKs and decompiled output stay in the ignored
`reverse-engineering/` directory and are deliberately absent from Git history.

## Build and test

```bash
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
cd rust
cargo test --workspace
cargo fmt --check
```

Current test count: **30** (23 core + 7 FFI).

Build the iOS Rust library:

```bash
cargo build -p ctp500-ffi --release --target aarch64-apple-ios
```

Build and install the iPhone app:

```bash
cd ../apple/ImagePrint
xcodegen generate
xcodebuild -project ImagePrint.xcodeproj -scheme ImagePrint \
  -configuration Debug -destination 'generic/platform=iOS' \
  -derivedDataPath build -allowProvisioningUpdates build
xcrun devicectl device install app --device 00008160-00010DAA10834036 \
  build/Build/Products/Debug-iphoneos/ImagePrint.app
```

The app does **not** auto-print on a normal launch. Automation is opt-in:

```bash
xcrun devicectl device process launch --device 00008160-00010DAA10834036 \
  --console -e '{"AUTO_TARGET":"DP_S1","AUTO_PRINT":"1"}' \
  com.ctp500print.ImagePrint
```

`AUTO_TARGET` connects to the first peripheral whose name contains the value;
`AUTO_PRINT=1` then loads and prints the demo image once. The iPhone must be
unlocked for `devicectl` launch.

## Design notes

- **Raster-only app path.** Photos, text, and test patterns are rendered into a
  384-dot monochrome bitmap. Built-in ESC/POS text was not physically confirmed.
- **Floyd–Steinberg is the default.** It diffuses all error and preserves more
  photo detail. Atkinson intentionally discards 2/8 of the error and looks
  sparser, which reads as lower quality on this printhead.
- **Contrast is applied before dithering.** The UI exposes a `0.80–2.00` S-curve
  around mid-gray; the default is `1.15`.
- **One S1 raster command per page.** Splitting into 255-row blocks causes
  visible blank bands. Blank space is encoded as raster rows, not `ESC J`
  feed commands, so margins cannot shift independently of the image.
- **BLE writes are paced.** The app decodes `FF03` credits/packet limit, chunks
  writes to the announced payload limit, and pumps them serially with response.
- **S1 completion ordering matters.** Replies are cleared just before the last
  raster chunk, not between that chunk and stop. A completion reply can arrive
  before stop; the stop command may be silent.

## Third-party libraries and frameworks

The project has no third-party runtime library beyond the Rust crates below.
Apple and Android system frameworks are listed separately.

### Rust crates (direct + transitive, from `rust/Cargo.lock`)

Direct dependencies are marked **direct**. Every other row is pulled in
transitively. Versions and licences were read from `Cargo.lock` and the
crates.io API. Regenerate this inventory after any dependency change.

| Crate | Version | Licence | Link |
|---|---:|---|---|
| `bytes` | 1.12.2 | MIT | https://crates.io/crates/bytes/1.12.2 |
| `cesu8` | 1.1.0 | Apache-2.0/MIT | https://crates.io/crates/cesu8/1.1.0 |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | https://crates.io/crates/cfg-if/1.0.5 |
| `combine` | 4.6.9 | MIT | https://crates.io/crates/combine/4.6.9 |
| `core_detect` | 1.0.0 | MIT/Apache-2.0 | https://crates.io/crates/core_detect/1.0.0 |
| `encoding_rs` | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause | https://crates.io/crates/encoding_rs/0.8.44 |
| `escpos` **direct** | 0.20.2 | MIT | https://crates.io/crates/escpos/0.20.2 |
| `foldhash` | 0.2.0 | Zlib | https://crates.io/crates/foldhash/0.2.0 |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 | https://crates.io/crates/hashbrown/0.17.2 |
| `jni` **direct** | 0.21.1 | MIT/Apache-2.0 | https://crates.io/crates/jni/0.21.1 |
| `jni-sys` | 0.3.1 | MIT OR Apache-2.0 | https://crates.io/crates/jni-sys/0.3.1 |
| `jni-sys` | 0.4.1 | MIT OR Apache-2.0 | https://crates.io/crates/jni-sys/0.4.1 |
| `jni-sys-macros` | 0.4.1 | MIT OR Apache-2.0 | https://crates.io/crates/jni-sys-macros/0.4.1 |
| `log` | 0.4.35 | MIT OR Apache-2.0 | https://crates.io/crates/log/0.4.35 |
| `memchr` | 2.8.3 | Unlicense OR MIT | https://crates.io/crates/memchr/2.8.3 |
| `multiversion_no_op` | 1.0.0 | Apache-2.0 OR MIT | https://crates.io/crates/multiversion_no_op/1.0.0 |
| `proc-macro2` | 1.0.107 | MIT OR Apache-2.0 | https://crates.io/crates/proc-macro2/1.0.107 |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | https://crates.io/crates/quote/1.0.47 |
| `rustversion` | 1.0.23 | MIT OR Apache-2.0 | https://crates.io/crates/rustversion/1.0.23 |
| `same-file` | 1.0.6 | Unlicense/MIT | https://crates.io/crates/same-file/1.0.6 |
| `scopeguard` | 1.2.0 | MIT OR Apache-2.0 | https://crates.io/crates/scopeguard/1.2.0 |
| `simdutf8` | 0.1.5 | MIT OR Apache-2.0 | https://crates.io/crates/simdutf8/0.1.5 |
| `spin` | 0.12.3 | MIT | https://crates.io/crates/spin/0.12.3 |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | https://crates.io/crates/syn/2.0.119 |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 | https://crates.io/crates/thiserror/1.0.69 |
| `thiserror-impl` | 1.0.69 | MIT OR Apache-2.0 | https://crates.io/crates/thiserror-impl/1.0.69 |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://crates.io/crates/unicode-ident/1.0.27 |
| `walkdir` | 2.5.1 | Unlicense/MIT | https://crates.io/crates/walkdir/2.5.1 |
| `winapi-util` | 0.1.11 | Unlicense OR MIT | https://crates.io/crates/winapi-util/0.1.11 |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 | https://crates.io/crates/windows-link/0.2.1 |
| `windows-sys` | 0.45.0 | MIT OR Apache-2.0 | https://crates.io/crates/windows-sys/0.45.0 |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows-sys/0.61.2 |
| `windows-targets` | 0.42.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows-targets/0.42.2 |
| `windows_aarch64_gnullvm` | 0.42.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows_aarch64_gnullvm/0.42.2 |
| `windows_aarch64_msvc` | 0.42.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows_aarch64_msvc/0.42.2 |
| `windows_i686_gnu` | 0.42.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows_i686_gnu/0.42.2 |
| `windows_i686_msvc` | 0.42.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows_i686_msvc/0.42.2 |
| `windows_x86_64_gnu` | 0.42.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows_x86_64_gnu/0.42.2 |
| `windows_x86_64_gnullvm` | 0.42.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows_x86_64_gnullvm/0.42.2 |
| `windows_x86_64_msvc` | 0.42.2 | MIT OR Apache-2.0 | https://crates.io/crates/windows_x86_64_msvc/0.42.2 |

`windows-*` crates are target-specific transitive dependencies and are not
linked into the iOS/macOS/Android builds. `font8x8` was removed when the app
switched to raster-only output and is not in the current dependency graph.

### Apple system frameworks

| Framework | Used for | Documentation |
|---|---|---|
| SwiftUI | app UI | https://developer.apple.com/documentation/swiftui |
| UIKit | image rendering, `UIImage`, `UIColor`, `UIFont` | https://developer.apple.com/documentation/uikit |
| PhotosUI | photo-library picker | https://developer.apple.com/documentation/photosui |
| CoreBluetooth | BLE scan, connect, write, notify | https://developer.apple.com/documentation/corebluetooth |
| Foundation | `Data`, `UUID`, process environment, timers | https://developer.apple.com/documentation/foundation |
| CoreGraphics | grayscale `CGContext`, `CGImage`, `CGDataProvider` | https://developer.apple.com/documentation/coregraphics |
| Dispatch | serial BLE write pump, completion timers | https://developer.apple.com/documentation/dispatch |
| Darwin / libSystem | macOS POSIX serial `open`, `termios`, `poll` | https://developer.apple.com/documentation/kernel |

### Android / Kotlin / Java

| API / library | Used for | Documentation |
|---|---|---|
| Android SDK `BluetoothAdapter` | adapter lookup, discovery cancellation | https://developer.android.com/reference/android/bluetooth/BluetoothAdapter |
| Android SDK `BluetoothSocket` | classic SPP RFCOMM transport | https://developer.android.com/reference/android/bluetooth/BluetoothSocket |
| Android SDK `OutputStream` | writing bytes to RFCOMM | https://developer.android.com/reference/java/io/OutputStream |
| Java `UUID` | SPP service UUID | https://docs.oracle.com/en/java/javase/17/docs/api/java.base/java/util/UUID.html |
| Android NDK | building `libctp500_jni.so` | https://developer.android.com/ndk |
| Kotlin standard library | Kotlin wrapper | https://kotlinlang.org/docs/home.html |

### Build tools

| Tool | Licence | Link |
|---|---|---|
| Rust / Cargo | MIT OR Apache-2.0 | https://www.rust-lang.org |
| XcodeGen | MIT | https://github.com/yonaskolb/XcodeGen |
| Xcode / `xcodebuild` | Apple terms | https://developer.apple.com/xcode |
| Android SDK / NDK | Android SDK terms | https://developer.android.com/studio |

## Protocol references and prior art

These sources were used to derive byte-exact sequences. No source code is
vendored from them.

| Source | Licence | What was used |
|---|---|---|
| [`MarvinQuevedo/s1print`](https://github.com/MarvinQuevedo/s1print) | MIT | S1 `10 FF …` command map, density, one-raster-per-page, feed lengths, SPP RFCOMM 1, BLE credit flow |
| [`s1print` PROTOCOL.md](https://github.com/MarvinQuevedo/s1print/blob/main/docs/PROTOCOL.md) | MIT | status, density, start/stop, raster bytes |
| [`s1print` LUCKPRINTER_SDK.md](https://github.com/MarvinQuevedo/s1print/blob/main/docs/LUCKPRINTER_SDK.md) | MIT | LuckPrinter family framing, DP_S1 112-dot final feed |
| [`s1print` PAPER.md](https://github.com/MarvinQuevedo/s1print/blob/main/docs/PAPER.md) | MIT | one full-page raster; wait for final `OK` |
| [`s1print` FIELD_NOTES.md](https://github.com/MarvinQuevedo/s1print/blob/main/docs/FIELD_NOTES.md) | MIT | reply ordering, `FF03` credit pacing, error abort, no `ESC J` blank-row feed |
| [`0xMH/fichero-printer`](https://github.com/0xMH/fichero-printer) | MIT | AiYin/LuckPrinter sibling command set |
| [`escpos` crate](https://crates.io/crates/escpos/0.20.2) | MIT | ESC/POS command construction |
| [`python-escpos`](https://github.com/python-escpos/python-escpos) | MIT | comparison of generic ESC/POS density/speed commands (not used at runtime) |
| [`escpos-printer-db`](https://github.com/receipt-print-hq/escpos-printer-db) | MIT | capability research only |

## Limitations

- The CTP500 app path is raster-only; built-in ESC/POS text is not relied on.
- S1 density uses the LuckPrinter `10 FF 10 00 n` frame, not CTP500 `0xA4`
  quality or generic `GS | n`.
- macOS classic SPP writes reliably but inbound reads are unreliable; use the
  iPhone BLE path for bidirectional work.
- The iPhone must be unlocked for `devicectl` launch.
- S1 density darkness has a live `OK` acknowledgement but has not yet been
  compared side-by-side on paper.
