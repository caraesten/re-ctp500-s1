//! Device constants confirmed live on the CTP500.

/// Marketing/model name.
pub const MODEL: &str = "CTP500";

/// Printable width in dots.
pub const WIDTH_DOTS: u32 = 384;

/// Bytes per raster row at full width.
pub const BYTES_PER_ROW: u32 = WIDTH_DOTS / 8;

/// Length of the `RS G 3` status record.
pub const STATUS_LEN: usize = 38;

/// Advertised BLE service on the tested unit.
pub const BLE_ADVERTISED_SERVICE: u16 = 0xAF30;

/// ISSC/BM70 Transparent UART service UUID.
pub const BLE_SERVICE_UUID: &str = "49535343-FE7D-4AE5-8FA9-9FAFD205E455";

/// Host→printer write characteristic (Transparent UART TX).
pub const BLE_WRITE_UUID: &str = "49535343-8841-43F4-A8D4-ECBE34729BB3";

/// Printer→host notify characteristic (Transparent UART RX).
pub const BLE_NOTIFY_UUID: &str = "49535343-1E4D-4BD9-BA61-23C647249616";

/// Classic SPP service UUID used by Android/Linux.
pub const SPP_UUID: &str = "00001101-0000-1000-8000-00805F9B34FB";

/// RFCOMM channel used by the CTP500.
pub const RFCOMM_CHANNEL: u8 = 1;
