//! Transport abstraction plus a small synchronous printer session.
//!
//! Platform code (Swift/CoreBluetooth, Kotlin/BluetoothSocket, Linux RFCOMM)
//! implements [`Transport`]; the crate owns byte encoding, status parsing and
//! job sequencing.

use std::io;

use crate::escpos;
use crate::status::{parse_status, PrinterStatus};

/// Bidirectional byte transport to the printer.
///
/// `read` may block; implementors should apply a short timeout (the status
/// record is 38 bytes and arrives immediately on a healthy link).
pub trait Transport {
    fn write_all(&mut self, data: &[u8]) -> io::Result<()>;
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;
}

/// A connected printer session.
pub struct Printer<T: Transport> {
    transport: T,
}

impl<T: Transport> Printer<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Send raw bytes.
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.transport.write_all(bytes)
    }

    /// Send a fully-built job.
    pub fn print(&mut self, job: &[u8]) -> io::Result<()> {
        self.send(job)
    }

    /// Request and parse the ASCII status record (`RS G 3`).
    pub fn status(&mut self) -> io::Result<PrinterStatus> {
        self.send(&escpos::status_request(3))?;
        let mut buf = [0u8; 64];
        let n = self.transport.read(&mut buf)?;
        parse_status(&buf[..n])
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no printer status"))
    }

    /// Read whatever is pending (notifications / status pushes).
    pub fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.transport.read(buf)
    }
}

/// `std::fs::File` transport for Linux/macOS RFCOMM serial devices.
///
/// On macOS the `/dev/cu.*` RFCOMM node accepts writes but inbound data is
/// unreliable; prefer CoreBluetooth for bidirectional work there.
impl Transport for std::fs::File {
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        std::io::Write::write_all(self, data)?;
        std::io::Write::flush(self)
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        std::io::Read::read(self, buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Loopback {
        written: Vec<u8>,
        response: Vec<u8>,
    }

    impl Transport for Loopback {
        fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
            self.written.extend_from_slice(data);
            Ok(())
        }

        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.response.len().min(buf.len());
            buf[..n].copy_from_slice(&self.response[..n]);
            Ok(n)
        }
    }

    #[test]
    fn status_round_trip() {
        let mut p = Printer::new(Loopback {
            written: Vec::new(),
            response: b"HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,".to_vec(),
        });
        let s = p.status().unwrap();
        assert_eq!(s.volt_mv, Some(8321));
        assert_eq!(p.transport().written, vec![0x1E, 0x47, 0x03]);
    }
}
