# Image Print (iOS)

SwiftUI app that picks a photo (or uses a built-in test pattern), converts it to
384-dot grayscale, adjusts contrast, dithers it in Rust (Floyd–Steinberg by
default, Atkinson selectable), builds a complete raster job in Rust, and prints
over CoreBluetooth to either printer:

| Printer | Service | Write characteristic |
|---|---|---|
| CTP500 / CorePrint | `49535343-FE7D-4AE5-8FA9-9FAFD205E455` | `49535343-8841-43F4-A8D4-ECBE34729BB3` |
| S1 / `DP_S1_…` | `FF00` | `FF02` |

Both paths were physically confirmed with a 384×220 demo image. Text is
rasterized; no built-in ESC/POS text path is relied on.

The two printers use different job framing:

- **CTP500:** `ESC @` → vendor start `1D 49 F0 19` → `GS v 0` → feed → vendor
  end `0A 0A 0A 9A`.
- **S1:** density `10 FF 10 00 0/1/2` → wake → `10 FF F1 03` → **one**
  full-page `GS v 0` → 112-dot feed → `10 FF F1 45`.
  Replies are discarded just before the last raster chunk. Completion (`OK` or
  lone `AA`) may arrive before stop, and stop may get no reply, so the app
  accepts a completion from that point through stop instead of requiring a
  post-stop reply. Live completion was a lone `AA` on `FF01`. Splitting an S1
  page into 255-row blocks causes visible blank bands, so it is intentionally
  one raster command per page.
  `FF03` `01 NN`/`02 LL HH` is decoded as credits/packet size; `FF01` `FF xx`
  aborts with out-of-paper/cover/heat/battery errors.

The S1 density picker (Light / Medium / Dark) maps directly to the LuckPrinter
density frame. It is hidden for CTP500, whose APK energy/quality frames are
documented but not part of the shipping protocol library.

Third-party inventory and protocol-source citations: [`../../README.md`](../../README.md).

Floyd–Steinberg diffuses all error, so it preserves more photo detail than
Atkinson. Atkinson intentionally discards 2/8 of the error and looks sparser,
which reads as lower quality on the S1. The contrast slider applies an S-curve
around mid-gray before dithering; the default is `1.15`.

## Build

```bash
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
cd rust
cargo build -p ctp500-ffi --release --target aarch64-apple-ios

cd ../apple/ImagePrint
xcodegen generate
xcodebuild -project ImagePrint.xcodeproj -scheme ImagePrint \
  -configuration Debug -destination 'generic/platform=iOS' \
  -derivedDataPath build -allowProvisioningUpdates build

xcrun devicectl device install app --device 00008160-00010DAA10834036 \
  build/Build/Products/Debug-iphoneos/ImagePrint.app
xcrun devicectl device process launch --device 00008160-00010DAA10834036 \
  --console com.ctp500print.ImagePrint
```

## Automated smoke test

`AUTO_TARGET` auto-connects to the first peripheral whose name contains the
value; `AUTO_PRINT=1` then loads and prints the demo image once the transport is
selected.

```bash
xcrun devicectl device process launch --device 00008160-00010DAA10834036 \
  --console -e '{"AUTO_TARGET":"DP_S1","AUTO_PRINT":"1"}' \
  com.ctp500print.ImagePrint

xcrun devicectl device process launch --device 00008160-00010DAA10834036 \
  --console -e '{"AUTO_TARGET":"CorePrint","AUTO_PRINT":"1"}' \
  com.ctp500print.ImagePrint
```

The iPhone must be unlocked for `devicectl` launch.
