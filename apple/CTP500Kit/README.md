# CTP500Kit (Swift wrapper)

Reusable Swift wrapper around the Rust `ctp500` C ABI.

- `CTP500.swift` — job builders and status parsing over the C ABI.
- `SerialTransport.swift` — POSIX serial transport for macOS (`/dev/cu.CorePrint-85A8`).
- `main.swift` — small macOS CLI example.

The iPhone probe app (`apple/Probe`) shows the CoreBluetooth transport for
iOS: scan, connect to `CorePrint-85A8`, subscribe to
`49535343-1E4D-4BD9-BA61-23C647249616`, write to
`49535343-8841-43F4-A8D4-ECBE34729BB3`.

## Build the Rust static library

```bash
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
cd rust
cargo build -p ctp500-ffi --release --target aarch64-apple-darwin
cargo build -p ctp500-ffi --release --target aarch64-apple-ios
```

## Build the macOS example

```bash
cd apple/CTP500Kit
swiftc -import-objc-header CTP500-Bridging-Header.h \
  CTP500.swift SerialTransport.swift main.swift \
  ../../rust/target/aarch64-apple-darwin/release/libctp500.a \
  -o ctp500kit
```

Run:

```bash
./ctp500kit /dev/cu.CorePrint-85A8 status
./ctp500kit /dev/cu.CorePrint-85A8 text "Hello from Swift"
./ctp500kit /dev/cu.CorePrint-85A8 raster 3
```

macOS writes succeed; status reads are unreliable. For bidirectional use,
run the iPhone probe or an iOS app using CoreBluetooth.

## iOS app integration

1. Add `libctp500.a` to the target (Rust `aarch64-apple-ios` build).
2. Add `CTP500.swift` and the bridging header to the app target.
3. Implement CoreBluetooth transport with the ISSC UART UUIDs above.
4. Call `CTP500.statusRequest()`, `CTP500.textJob(...)`, `CTP500.blackRows(...)`.
