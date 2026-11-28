//! CTP500-specific ESC/POS glue.
//!
//! Standard command construction is delegated to the mature
//! [`escpos`](https://crates.io/crates/escpos) crate. This module only adds
//! the pieces that are unique to this printer:
//!
//! * the `RS G 3` vendor status request (`1E 47 03`),
//! * the observed start/end-of-print sequences,
//! * `GS v 0` raster packing for raw 1-byte-per-pixel buffers,
//! * a [`BufferDriver`] so jobs can be built into bytes for the C ABI.

use std::sync::{Arc, Mutex};

use ::escpos::driver::Driver;
use ::escpos::errors::Result as EscposResult;

pub use ::escpos::utils::JustifyMode;

/// Horizontal justification, mirrored as a small C-friendly enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Align {
    #[default]
    Left = 0,
    Center = 1,
    Right = 2,
}

impl Align {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Left),
            1 => Some(Self::Center),
            2 => Some(Self::Right),
            _ => None,
        }
    }

    pub fn to_justify(self) -> JustifyMode {
        match self {
            Self::Left => JustifyMode::LEFT,
            Self::Center => JustifyMode::CENTER,
            Self::Right => JustifyMode::RIGHT,
        }
    }
}

/// `RS G n` (`1E 47 n`) vendor real-time status request.
///
/// The CTP500 answers channel 3 with a 38-byte ASCII record:
/// `HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,`.
pub fn status_request(channel: u8) -> Vec<u8> {
    vec![0x1E, 0x47, channel]
}

/// Vendor start-of-print sequence observed in a working capture.
pub fn start_print() -> Vec<u8> {
    vec![0x1D, 0x49, 0xF0, 0x19]
}

/// Vendor end-of-print sequence observed in a working capture.
pub fn end_print() -> Vec<u8> {
    vec![0x0A, 0x0A, 0x0A, 0x9A]
}

/// `GS v 0` raster bit image for a raw pixel buffer.
pub fn raster(img: &crate::raster::MonoImage) -> Vec<u8> {
    crate::raster::encode_gs_v0(img)
}

/// An in-memory [`Driver`] that collects everything a [`escpos::Printer`]
/// emits, so jobs can be returned as byte slices across FFI.
#[derive(Debug, Clone, Default)]
pub struct BufferDriver {
    buf: Arc<Mutex<Vec<u8>>>,
}

impl BufferDriver {
    pub fn new() -> Self {
        Self::default()
    }

    /// Copy out the bytes collected so far.
    pub fn bytes(&self) -> Vec<u8> {
        self.buf.lock().expect("buffer driver poisoned").clone()
    }

    /// Take the bytes, leaving the buffer empty.
    pub fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.buf.lock().expect("buffer driver poisoned"))
    }
}

impl Driver for BufferDriver {
    fn name(&self) -> String {
        "ctp500-buffer".to_string()
    }

    fn write(&self, data: &[u8]) -> EscposResult<()> {
        self.buf
            .lock()
            .expect("buffer driver poisoned")
            .extend_from_slice(data);
        Ok(())
    }

    fn read(&self, _buf: &mut [u8]) -> EscposResult<usize> {
        Ok(0)
    }

    fn flush(&self) -> EscposResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_request_is_rs_g_3() {
        assert_eq!(status_request(3), vec![0x1E, 0x47, 0x03]);
    }

    #[test]
    fn vendor_sequences() {
        assert_eq!(start_print(), vec![0x1D, 0x49, 0xF0, 0x19]);
        assert_eq!(end_print(), vec![0x0A, 0x0A, 0x0A, 0x9A]);
    }

    #[test]
    fn buffer_driver_collects() {
        let d = BufferDriver::new();
        d.write(&[1, 2, 3]).unwrap();
        assert_eq!(d.bytes(), vec![1, 2, 3]);
        assert_eq!(d.take(), vec![1, 2, 3]);
        assert!(d.bytes().is_empty());
    }
}
