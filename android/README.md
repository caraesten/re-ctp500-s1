# Android wrapper

`CTP500.kt` contains:

- `CTP500` — Kotlin bindings to the Rust `ctp500-jni` library (`nativeStatusRequest`, `nativeTextJob`, `nativeImageJob`, `nativeParseStatusJson`).
- `CTP500Printer` — classic SPP RFCOMM transport using `BluetoothSocket` and UUID `00001101-0000-1000-8000-00805F9B34FB` (channel 1).

Android supports classic SPP, which is the transport the CorePrint app's CTP500 entry selects (`useSPP=true`). The same ESC/POS bytes also work over the BLE ISSC UART service if you implement a `BluetoothGatt` transport:
service `49535343-FE7D-4AE5-8FA9-9FAFD205E455`, write `49535343-8841-43F4-A8D4-ECBE34729BB3`, notify `49535343-1E4D-4BD9-BA61-23C647249616`.

## Build the native library

```bash
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android

NDK=$HOME/Library/Android/sdk/ndk/26.1.10909125
TC=$NDK/toolchains/llvm/prebuilt/darwin-x86_64

export AR_aarch64_linux_android=$TC/bin/llvm-ar
export CC_aarch64_linux_android=$TC/bin/aarch64-linux-android24-clang
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$CC_aarch64_linux_android

export AR_armv7_linux_androideabi=$TC/bin/llvm-ar
export CC_armv7_linux_androideabi=$TC/bin/armv7a-linux-androideabi24-clang
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER=$CC_armv7_linux_androideabi

export AR_x86_64_linux_android=$TC/bin/llvm-ar
export CC_x86_64_linux_android=$TC/bin/x86_64-linux-android24-clang
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER=$CC_x86_64_linux_android

cd rust
for t in aarch64-linux-android armv7-linux-androideabi x86_64-linux-android; do
  cargo build -p ctp500-jni --release --target "$t"
done
```

Copy the `.so` files into your app:

```
app/src/main/jniLibs/arm64-v8a/libctp500_jni.so
app/src/main/jniLibs/armeabi-v7a/libctp500_jni.so
app/src/main/jniLibs/x86_64/libctp500_jni.so
```

## Manifest

```xml
<uses-permission android:name="android.permission.BLUETOOTH_CONNECT" />
<uses-permission android:name="android.permission.BLUETOOTH_SCAN" />
```

## Usage

```kotlin
val printer = CTP500Printer.connect(adapter, "16:2E:58:C8:85:A8")
printer.status(3)
printer.printText("Hello CTP500\nESC/POS over BLE\n", CTP500.Align.CENTER)
printer.printBlackRows(3)
printer.close()
```
