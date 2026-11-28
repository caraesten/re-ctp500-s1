//! CTP500 thermal printer library.
//!
//! # What actually works (confirmed live)
//!
//! The CTP500 firmware speaks **ESC/POS over a transparent Bluetooth UART**:
//!
//! * BLE: ISSC/BM70 Transparent UART (`49535343-FE7D-…`), write
//!   `49535343-8841-…`, notify `49535343-1E4D-…`; advertised service `AF30`.
//! * Classic SPP: UUID `00001101-…`, RFCOMM channel 1 (Linux/Android).
//!
//! Status: `1E 47 03` returns
//! `HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,`.
//! Images: `GS v 0` (`1D 76 30 00 …`), 384 dots wide, MSB-first packing.
//! Start sequence `1D 49 F0 19`, end sequence `0A 0A 0A 9A`.
//!
//! # What does *not* work
//!
//! The proprietary `0x51 0x78 …` frames reconstructed from the CorePrint
//! 1.0.32 APK are ignored by this unit. They are documented in
//! `CTP500-FINDINGS.md` for reference, but are not part of this library.
//!
//! # Architecture
//!
//! This crate is transport-agnostic. Platform wrappers implement
//! [`Transport`] (CoreBluetooth on iOS/macOS, `BluetoothSocket` on Android,
//! RFCOMM on Linux) and call the builders/parsers here through the C ABI in
//! `ctp500-ffi`.

pub mod device;
pub mod dither;
pub mod escpos;
pub mod job;
pub mod raster;
pub mod s1;
pub mod status;
pub mod transport;

pub use device::{
    BLE_ADVERTISED_SERVICE, BLE_NOTIFY_UUID, BLE_SERVICE_UUID, BLE_WRITE_UUID, BYTES_PER_ROW,
    MODEL, RFCOMM_CHANNEL, SPP_UUID, STATUS_LEN, WIDTH_DOTS,
};
pub use dither::{atkinson, floyd_steinberg};
pub use escpos::{Align, BufferDriver};
pub use job::{image_job, text_job, JobError, JobResult, TextOptions};
pub use raster::MonoImage;
pub use status::{parse_status, PrinterStatus};
pub use transport::{Printer, Transport};
