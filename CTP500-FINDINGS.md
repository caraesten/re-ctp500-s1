# CTP500 (CorePrint) / S1 Thermal Protocol — Reverse-Engineering Findings

**Status date:** 2026-11-27 · **Method:** REA (`rea-agents` 6.10.1) + JADX 0.7.1 static analysis of `com.coreprint` 1.0.32, plus live Bluetooth testing on macOS and iPhone.

**Artifacts:** local APKs, decompiled sources, and REA output are under `reverse-engineering/` (gitignored, never committed). The shipped source lives in `rust/`, `apple/Probe/`, and `apple/ImagePrint/`. Third-party library inventory: [`README.md`](README.md).

---

## 1. Bottom line (corrected by live testing)

- **The CTP500 firmware speaks ESC/POS raster over its BLE Transparent-UART channel.** This is confirmed live: a status request returns an ASCII record, and a `GS v 0` raster job physically prints.
- **The S1 (`DP_S1_…`) takes the same raster bytes over `FF00/FF02`.** Photos and text are rendered to a 384-dot bitmap, Floyd–Steinberg-dithered by default, and printed; this was physically confirmed on both printers.
- The CorePrint Android app also contains a **proprietary framed protocol** (`com.lib.blueUtils.BluetoothOrder` / `PrintDataUtils`). Those frames are byte-accurate and fully decoded below, but **this unit ignored them** over BLE and over macOS RFCOMM; they did not feed or print.
- Transport is dual-mode in the APK: classic SPP RFCOMM (`useSPP=true` for CTP500) and BLE GATT. On iOS, classic SPP is unavailable, but the printer's BLE **ISSC/BM70 Transparent-UART** service carries ESC/POS byte-for-byte.
- No CPCL, TSPL, or ZPL support was found.

The earlier “not ESC/POS” conclusion was based on APK constants alone and was wrong for this firmware. The app's proprietary protocol remains the best documentation of the vendor's own command model, but ESC/POS is the interoperable path that actually works.

---

## 2. Decisive live evidence — CONFIRMED

### 2.1 Status request

Request (channel 3 only):

```
1E 47 03          # RS G 3
```

Reply (38 bytes, ASCII, no terminator):

```
HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,
```

Parsed:

| Field | Value |
|---|---|
| hardware version (`HV`) | `V1.0A` |
| software version (`SV`) | `V1.30` |
| supply voltage (`VOLT`) | `8321 mV` |
| head resolution (`DPI`) | `384` |

Channels 1, 2, and 4 were silent on this unit; channel 3 answered repeatedly.

> `1E 47` is **RS G** (vendor real-time status), not `DLE EOT` (`10 04 n`). Do not substitute the standard ESC/POS status command.

### 2.2 Raster print

This exact job physically printed three black rows:

```
1B 40                            # ESC @ initialize
1D 49 F0 19                      # vendor start-of-print
1D 76 30 00 30 00 03 00          # GS v 0, 384 dots wide, 3 rows
<0xFF × 144>                     # 3 rows × 48 bytes, MSB-first
0A 0A 0A 9A                      # vendor end-of-print
```

Width is **384 dots** → **48 bytes per row**. Pixel packing is **MSB-first**: bit `7` is the leftmost dot of each byte.

### 2.3 Text print — not used; rasterize text instead

ESC/POS text bytes are accepted without an error acknowledgement, but **no physical text was observed** on either printer. The only physically confirmed output path is raster:

```
1B 40                            # ESC @ initialize
1D 49 F0 19                      # vendor start-of-print
1D 76 30 00 ...                  # GS v 0 raster
0A 0A 0A 9A                      # vendor end-of-print
```

The confirmed printing path is therefore raster-only: images (and any text) are rendered into a 384-dot monochrome bitmap and printed with `GS v 0`. The app does not depend on the unconfirmed built-in font/text path.

### 2.4 S1 printer — CONFIRMED LIVE, PROTOCOL DECODED

The S1 advertises as **`DP_S1_62F9_BLE`**. It is a **Luck Jingle S1 (Lujiang / LuckPrinter-family)** device; the open-source `MarvinQuevedo/s1print` implementation documents the same command set. It exposes a transparent UART on service `FF00`:

| Role | UUID |
|---|---|
| Service | `FF00` |
| Write (host → printer) | `FF02` (`write`, `writeNoRsp`) |
| Protocol replies | `FF01` when present |
| Credit / flow-control notifications | `FF03` |

Live `FF03` traffic (`01 0a`, `01 01`, `02 64 00`) is **credit flow control**, not status: `01 NN` adds NN packets of credit; `02 LL HH` sets the packet payload limit (`LL | HH << 8`). Print completion is `OK` or a lone `AA`; `FF xx` replies are errors. The same raster bytes that work on the CTP500 physically print on the S1, but the S1 has its own framing. The **status/model/firmware/battery** rows below are byte-exact from the S1 reference but were not exercised by this app's live test; density/start/raster/feed/stop were.

| Purpose | Bytes | Answer |
|---|---|---|
| Status | `10 FF 40` | status bitmask (`01` printing, `02` cover open, `04` out of paper, `08` low battery) |
| Model / firmware / serial | `10 FF 20 F0` / `F1` / `F2` | ASCII (`S1_LYiN48D_GY`, `V3.0.3`) |
| Battery | `10 FF 50 F1` | `00 nn` percent |
| Density | `10 FF 10 00 <0..2>` | `OK` (0 light, 1 medium, 2 dark) |
| Wake | 12 zero bytes | — |
| Start print (Lujiang) | `10 FF F1 03` | — |
| Raster | `1D 76 30 00 30 00 yL yH …` | `GS v 0`, 48 bytes/row, MSB-first, 1 = black |
| Feed | `1B 4A n` | `n = 80` PPS1, `112` DP_S1, `144` H models |
| End print | `10 FF F1 45` | `OK`/`AA` may arrive before stop; stop may be silent |

**Important:** send a page as **one** `GS v 0` command. Splitting a page into 255-row raster blocks produces visible blank bands on the S1; one full-page raster prints cleanly. `DP_S1` uses a final feed of **112 dots**. Do not close the BLE link at the density command's `OK`; wait for print completion. With one full-page raster the completion reply can arrive before `10 FF F1 45` is sent, so replies must not be cleared between the last raster chunk and stop.

Live iPhone run on `DP_S1_62F9_BLE` (density 1, 384×220 demo, 10,596 bytes):

```
FF03: 01 0a              # 10 packets of credit
FF03: 02 64 00           # packet payload limit = 100
FF02: density + wake + start + one GS v 0 + 112-dot feed + stop
FF01: 4f 4b              # "OK" for the density command
FF03: 01 01 × many       # one credit per packet
FF01: aa                 # final print-complete reply
```

So live S1 completion was a lone `AA` on `FF01`; the code also accepts ASCII `OK`. `FF03` is credit flow control, not status. The S1 also exposes an ISSC service, but `FF00/FF02` is the confirmed path.

---

## 3. ESC/POS command set in use

| Purpose | Bytes | Notes |
|---|---|---|
| Initialize | `1B 40` | `ESC @` |
| Status | `1E 47 03` | `RS G 3`; only channel 3 answers |
| Justify | `1B 61 n` | `0` left, `1` center, `2` right |
| Bold | `1B 45 n` | `n=0/1` |
| Text size | `1D 21 n` | `n = (width-1)<<4 \| (height-1)` |
| Feed lines | `1B 64 n` | `ESC d n` |
| Feed dots | `1B 4A n` | `ESC J n` |
| Start print | `1D 49 F0 19` | vendor sequence observed in a working capture; required before raster data |
| Raster | `1D 76 30 00 xL xH yL yH <rows>` | `GS v 0`, 384 dots wide |
| End print | `0A 0A 0A 9A` | vendor trailer |

Standard command construction is delegated to the Rust [`escpos`](https://crates.io/crates/escpos) crate (0.20.2). Only the vendor status/start/end sequences and raw raster packing are CTP500-specific.

---

## 4. Transport — CONFIRMED LIVE

### 4.1 BLE GATT — CTP500 (the iOS path)

The printer advertises service **`AF30`** and exposes the Microchip/ISSC **BM70 Transparent-UART** service:

| Role | UUID |
|---|---|
| Advertised service | `AF30` |
| Service | `49535343-FE7D-4AE5-8FA9-9FAFD205E455` |
| Write (host→printer) | `49535343-8841-43F4-A8D4-ECBE34729BB3` (`write`, `writeNoRsp`) |
| Notify (printer→host) | `49535343-1E4D-4BD9-BA61-23C647249616` (`read`, `notify`) |

Subscribe to the notify characteristic, then write ESC/POS bytes to the write characteristic. Every write was acknowledged, and the status reply arrived as a notification.

The APK also contains alternative GATT UUID sets for other models/firmwares: `FF00`/`FF02`, `AE00`/`AE01`, `AB00`/`AB01`. This unit uses the ISSC set.

### 4.2 BLE GATT — S1 (CONFIRMED LIVE)

| Role | UUID |
|---|---|
| Service | `FF00` |
| Write (host → printer) | `FF02` |
| Protocol replies | `FF01` when present |
| Credit / flow control | `FF03` |

The S1 writes the same ESC/POS raster bytes as the CTP500, wrapped in the LuckPrinter framing above. `FF03` carries credit/flow-control notifications (`01 NN` credits, `02 LL HH` packet size), not ESC/POS status records. `FF01` carries protocol replies when the firmware exposes it. Use `FF00/FF02` for printing.

### 4.3 Classic SPP (Android / desktop)

- UUID: `00001101-0000-1000-8000-00805F9B34FB`
- RFCOMM channel: **1** (channels 2 and 3 are rejected)
- macOS exposes `/dev/cu.CorePrint-85A8`.
- macOS RFCOMM opens and writes successfully, but **inbound reads are unreliable** in this environment (zero bytes received). Treat macOS SPP as write-only/experimental; use BLE on iPhone.

iOS cannot use classic SPP, so the BM70 BLE path is the supported iOS transport.

---

## 5. Device facts — CONFIRMED

- Bluetooth name: **`CorePrint-85A8`**
- Address: **`16:2E:58:C8:85:A8`**
- Vendor `0x0005`, Product `0xFFFF`, firmware `255.15.15`
- BLE advertised service: `AF30`
- Print width: **384 dots** = **48 bytes/row**
- Status record: **38 bytes**

---

## 6. Why the APK looked proprietary

The CorePrint app builds its own framed commands rather than emitting ESC/POS strings. Static search found no ESC/POS/CPCL/TSPL/ZPL markers because the app never composes those command names; it sends binary frames. For this CTP500 firmware, those frames were accepted at the transport layer but produced no status reply, no feed, and no print. ESC/POS bytes on the same BLE characteristic did work.

Possible explanations (unverified): the app's CTP500 entry (`useSPP=true`, `newFormat=false`) may target a different firmware build, may require an SPP-only handshake, or may need an app-level activation step. This does not block the ESC/POS implementation.

The frame format remains useful documentation for models that may use it, so it is recorded here. It is not implemented in the shipping Rust library because the tested CTP500 ignores it.

---

## 7. Legacy proprietary protocol — CONFIRMED STATIC (documented for reference)

### 7.1 Frame format

```
offset:  0     1      2     3     4        5        6..(6+len-1)   6+len   7+len
        0x51  class   cmd   dir   len_lo   len_hi   payload        CRC8    0xFF
```

- `0x51` — frame magic.
- `class`: `0x78` control/status/print; `0x79` file transfer.
- `dir`: `0x00` host→printer, `0x01` printer→host (parser ignores it).
- Length: little-endian at bytes 4–5; total frame length is `len + 8`.
- CRC-8: polynomial `0x07`, init `0x00`, over **payload only**; trailer `0xFF`.
- Some newer models prefix a `0x12` byte (`newFormat`).

### 7.2 Command map

| Cmd | Meaning |
|---|---|
| `A8` | getDevInfo |
| `A3` | getDevState |
| `BA` | battery / electric quantity |
| `BB` | getDevId |
| `A9` | updateDev |
| `A4` | quality 1–5 |
| `BE` | print mode (image/text/tattoo/label; gray variants) |
| `A1` | paper amount / upLabel |
| `AA`/`AB` | WiFi provisioning |
| `BD` | feedPaper(steps) |
| `AF` | heating energy / density |
| `BF` | raster row, RLE |
| `A2` | raster row, raw (LZO variant for CorePrint models) |
| `AE` | busy / paper-full push |
| `AC` | label-gap check |
| `A6` | stop / test-lattice |
| `01`/`02` | file transfer (class `0x79`) |

### 7.3 Legacy raster packing

- Input: one byte per pixel, `0` white, non-zero black.
- Raw `A2`: 8 pixels → one byte, **LSB-first** (bit `k` = pixel `8j+k`).
- RLE `BF`: byte `(pixel << 7) | count`, count 1..=127, longer runs split.
- Encoder chooses RLE unless `rle.len() > raw.len()`.
- CTP500 width 384 → 48 raw bytes/row.

### 7.4 CTP500 `DataBean` flags

`modelNo="Mini Printer"`, `headName="CTP500"`, `size/paperSize/printSize=384`, `oneLength=8`, `dpi=200`, speeds `20/20`, `imgMTU=180`, `newCompress=true`, `canChangeMTU=true`, energies `14000`, `paperNum=4`, `interval=4`, `useSPP=true`, `newFormat=false`, `canPrintLabel=true`, `grayPrint=true`, `grayDeepenEneragy=4715`, `slowInterval=50`, `grayImageSpeed=25`, `grayScale=0.9`.

These flags explain the APK's SPP-first design but do not change what the firmware accepts on BLE.

---

## 8. Rust library

Workspace: `rust/`

- `crates/ctp500` — protocol core.
  - `escpos.rs` — CTP500 vendor glue (`RS G 3` status, start/end sequences), `Align`, `BufferDriver`.
  - `job.rs` — text/image jobs built with the `escpos` crate.
  - `raster.rs` — `MonoImage`, MSB-first `GS v 0` packing.
  - `dither.rs` — Atkinson and Floyd–Steinberg error diffusion from 8-bit grayscale to 1-bit dots. Floyd–Steinberg is the default for photos.
  - `status.rs` — parses `HV=...,SV=...,VOLT=...,DPI=...`.
  - `transport.rs` — `Transport` trait and `Printer<T>`.
  - `device.rs` — model/width/UUID constants.
  - `s1.rs` — Luck Jingle S1 framing and page builder.

The proprietary `legacy_*` / frame / CRC / decoder modules were removed from the
library after live testing confirmed the CTP500 ignores those frames. Their
byte layout remains documented in section 7 for reference.
- `crates/ctp500-ffi` — C ABI (`staticlib` + `cdylib`).
  - `ctp500_status_request`, `ctp500_status_request_channel`
  - `ctp500_encode_text_job`
  - `ctp500_encode_image_job`
  - `ctp500_s1_status_request`, `ctp500_s1_density`, `ctp500_s1_image_job`
  - `ctp500_atkinson`, `ctp500_floyd_steinberg`
  - `ctp500_parse_status_json`
  - `ctp500_version`
  - Query-then-fill convention: `cap=0`/`out=NULL` returns `-(required_len)`.
- `crates/ctp500-cli` — host tool: `protocol`, `status`, `text`, `image`, `raster`, `decode-status`, `send`.

`cargo test --workspace` passes 30 tests (23 core + 7 FFI).

### 8.1 iOS wrappers

`apple/Probe/` is the protocol probe app. It links `libctp500.a`, wraps the C ABI in `Sources/CTP500.swift`, scans with CoreBluetooth, and sends the confirmed ESC/POS and S1 status queries plus a raster test job.

`apple/ImagePrint/` is the image-print app:

- picks a photo with `PhotosPicker` (or generates a built-in test pattern),
- converts it to 8-bit grayscale at 384 dots wide,
- applies contrast adjustment and dithers with Rust `ctp500_floyd_steinberg` (default) or `ctp500_atkinson`,
- calls Rust `ctp500_encode_image_job` for CTP500 or `ctp500_s1_image_job` for S1,
- auto-selects the `FF00/FF02` transport for S1 and the ISSC `49535343-8841-…` transport for CTP500,
- for S1: sends density → wake → start → one full-page raster → 112-dot feed → stop; discards earlier replies just before the last raster chunk, then accepts `OK`/`AA` from that point through stop (the stop command may get no reply); decodes `FF03` credits/packet limit for chunk sizing and aborts on `FF01` `FF xx` errors,
- chunks the job into BLE writes and prints.

**Confirmed live on both printers:** the 384×220 demo image printed on `DP_S1_62F9_BLE` and on `CorePrint-85A8`. Floyd–Steinberg is now the default because Atkinson’s 6/8 error diffusion produces visibly sparser, lower-detail dots on the S1. The app now exposes S1 density (`10 FF 10 00 0/1/2`) and builds one full-page raster per page. The S1 path completed on a live run: density `OK` (`4f 4b`), then final `AA` on `FF01`. The light/medium/dark darkness comparison still needs paper-level testing.

Confirmed live from the iPhone:

- Rust version `0.1.0` loaded.
- Status request on channel 3 returned the 38-byte record.
- Rust text job and Rust raster job were written successfully.
- Channels 1, 2, 4 were silent; channel 3 replied.

Build and install:

```bash
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
cd rust
cargo build -p ctp500-ffi --release --target aarch64-apple-ios

cd ../apple/Probe
xcodegen generate
xcodebuild -project CTP500Probe.xcodeproj -scheme CTP500Probe \
  -configuration Debug -destination 'generic/platform=iOS' \
  -derivedDataPath build build

xcrun devicectl device install app --device 00008160-00010DAA10834036 \
  build/Build/Products/Debug-iphoneos/CTP500Probe.app
xcrun devicectl device process launch --device 00008160-00010DAA10834036 \
  --console com.ctp500probe.CTP500Probe
```

Signing team: `F6Q9WB4KR2` (the real TeamIdentifier; the certificate label `QA9FNWKM9U` is misleading).

### 8.2 macOS

`apple/CTP500Kit` contains a reusable Swift wrapper plus `SerialTransport` (POSIX termios/poll). Build it with `swiftc` against `libctp500.a`; see its README. The Rust CLI is also available for write-only tests:

```bash
cargo run -p ctp500-cli -- text /dev/cu.CorePrint-85A8 "macOS test" center 3
cargo run -p ctp500-cli -- status /dev/cu.CorePrint-85A8
```

macOS RFCOMM writes succeed; inbound status reads are not reliable here. BLE is the bidirectional path.

### 8.3 Android

`rust/crates/ctp500-jni` exposes the Rust core as JNI functions, built as `libctp500_jni.so` for `arm64-v8a`, `armeabi-v7a`, and `x86_64`. `android/CTP500.kt` provides:

- `CTP500` — bindings for status/text/image jobs and status JSON.
- `CTP500Printer` — classic SPP RFCOMM transport (`BluetoothSocket`, UUID `00001101-…`, channel 1).

Android supports classic SPP, which matches the APK's CTP500 `useSPP=true` path. The same bytes also work over the BLE ISSC service if a `BluetoothGatt` transport is used.

---

## 9. Reproduction commands

```bash
# Static analysis environment
export PATH=/opt/homebrew/bin:$PATH            # node v26.13.1
export REA_JADX_MCP_JAR=/Users/carahurtle/tools/rea/jadx-headless-mcp-0.7.1-all.jar
export REA_JADX_HEAP_MIB=4096
export JAVA_HOME=$(/usr/libexec/java_home -v 17)

npx -y rea-agents@latest inspect-android-method \
  reverse-engineering/extracted/com.coreprint.apk \
  com.lib.blueUtils.PrintDataUtils feedPaper --json

# CRC-8 check (legacy protocol; poly 0x07, init 0x00, payload-only)
node -e 'f=p=>p.reduce((c,b)=>{c^=b;for(i=0;i<8;i++)c=c&0x80?(c<<1)^7&255:c<<1&255;return c},0);
console.log(f([0x64,0]).toString(16), f([0x1,0]).toString(16))'   # a1 15
```

---

## 10. Open items

1. **S1 density/darkness needs a physical comparison.** The command (`10 FF 10 00 n`) is byte-exact from the S1 reference, but light/medium/dark output has not yet been compared on paper.
2. Run the Android JNI/Kotlin wrapper on a device (RFCOMM channel 1); it builds for all three ABIs but has not yet been exercised on hardware.
3. macOS Swift wrapper is built and write-tested; macOS BLE scanning from CLI remains unreliable.
4. Determine why the CorePrint app's proprietary frames are ignored by this firmware (SPP-only handshake, activation state, or firmware variant).
5. The legacy LZO raster path and `0x12`-prefixed `new_*` frames remain unused by CTP500.
