//! Luck Jingle S1 / LuckPrinter command framing.
//!
//! Confirmed byte-exact against the open-source S1Print implementation and the
//! vendor SDK notes (Lujiang variant):
//!
//! * status query `10 FF 40` → one status byte,
//! * density `10 FF 10 00 <0..2>` → `OK`,
//! * wake = 12 zero bytes,
//! * start `10 FF F1 03`, stop `10 FF F1 45`,
//! * raster = ESC/POS `GS v 0` (`1D 76 30 00 …`), 48 bytes/row, MSB-first,
//! * feed = `1B 4A n` dots.
//!
//! The S1 printhead is 384 dots / 48 bytes wide. Send a page as **one**
//! `GS v 0` command: splitting it into 255-row blocks causes visible blank
//! bands. With one full-page command the printer may answer `OK` or `AA`
//! before the stop command is written, and the stop itself may get no reply;
//! callers must not discard the reply that arrives after the last raster
//! chunk. Feed differs by model: `PPS1` 80 dots, `DP_S1` 112, H models 144.

use crate::raster::{encode_gs_v0, MonoImage};

/// S1 printhead width in dots.
pub const WIDTH_DOTS: u32 = 384;
/// S1 printhead width in bytes (`384 / 8`).
pub const WIDTH_BYTES: usize = 48;
/// `PPS1` final feed, in dots.
pub const PPS1_FEED_DOTS: u16 = 80;
/// `DP_S1` final feed, in dots.
pub const DP_S1_FEED_DOTS: u16 = 112;
/// H-family final feed, in dots.
pub const H_FEED_DOTS: u16 = 144;
/// Maximum raster height accepted by `GS v 0`'s 16-bit height field.
pub const MAX_RASTER_ROWS: usize = u16::MAX as usize;

/// `10 FF 40`; the reply is a status bitmask (`01` printing, `02` cover open,
/// `04` out of paper, `08` low battery).
pub fn status_request() -> Vec<u8> {
    vec![0x10, 0xFF, 0x40]
}

/// `10 FF 10 00 n`, where `0` = light, `1` = medium, `2` = dark.
pub fn density(level: u8) -> Vec<u8> {
    vec![0x10, 0xFF, 0x10, 0x00, level.min(2)]
}

/// 12 zero bytes: wakes a sleeping S1 without printing.
pub fn wake() -> Vec<u8> {
    vec![0u8; 12]
}

/// `10 FF F1 03`: Lujiang start-of-print.
pub fn enable() -> Vec<u8> {
    vec![0x10, 0xFF, 0xF1, 0x03]
}

/// `10 FF F1 45`: end-of-print. Firmware may confirm with `OK`/`AA` before
/// this command is sent; the stop itself may get no reply.
pub fn stop() -> Vec<u8> {
    vec![0x10, 0xFF, 0xF1, 0x45]
}

/// Feed `dots` paper dots as repeated `1B 4A n` chunks (`n <= 255`).
pub fn feed(dots: u16) -> Vec<u8> {
    let mut out = Vec::new();
    let mut left = dots;
    while left > 0 {
        let n = left.min(255);
        out.extend_from_slice(&[0x1B, 0x4A, n as u8]);
        left -= n;
    }
    out
}

/// Build one complete S1 page:
/// density → wake → enable → one full-page raster → feed → stop.
///
/// `img` must be at most 384 dots wide. Keeping the page as a single
/// `GS v 0` command is what avoids the per-block white bands observed when
/// pages were split into 255-row raster blocks.
pub fn image_job(img: &MonoImage, density_level: u8, feed_dots: u16) -> Result<Vec<u8>, String> {
    if img.width() == 0 || img.height() == 0 {
        return Err("image must have non-zero width and height".into());
    }
    if img.bytes_per_row() > WIDTH_BYTES {
        return Err(format!(
            "S1 printhead is {WIDTH_DOTS} dots ({WIDTH_BYTES} bytes) wide; image needs {} bytes",
            img.bytes_per_row()
        ));
    }
    if img.height() as usize > MAX_RASTER_ROWS {
        return Err(format!("S1 raster exceeds {MAX_RASTER_ROWS} rows"));
    }

    let mut out = Vec::with_capacity(21 + img.raster_data_len() + 3 + 3);
    out.extend_from_slice(&density(density_level));
    out.extend_from_slice(&wake());
    out.extend_from_slice(&enable());
    out.extend_from_slice(&encode_gs_v0(img));
    out.extend_from_slice(&feed(feed_dots));
    out.extend_from_slice(&stop());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_bytes_are_byte_exact() {
        assert_eq!(status_request(), vec![0x10, 0xFF, 0x40]);
        assert_eq!(density(0), vec![0x10, 0xFF, 0x10, 0x00, 0x00]);
        assert_eq!(density(2), vec![0x10, 0xFF, 0x10, 0x00, 0x02]);
        assert_eq!(density(99), vec![0x10, 0xFF, 0x10, 0x00, 0x02]);
        assert_eq!(wake(), vec![0u8; 12]);
        assert_eq!(enable(), vec![0x10, 0xFF, 0xF1, 0x03]);
        assert_eq!(stop(), vec![0x10, 0xFF, 0xF1, 0x45]);
    }

    #[test]
    fn feed_splits_at_255_dots() {
        assert_eq!(feed(0), Vec::<u8>::new());
        assert_eq!(feed(112), vec![0x1B, 0x4A, 112]);
        assert_eq!(feed(256), vec![0x1B, 0x4A, 255, 0x1B, 0x4A, 1]);
    }

    #[test]
    fn page_is_one_full_raster_between_start_and_stop() {
        let img = MonoImage::filled(WIDTH_DOTS, 2, 1);
        let job = image_job(&img, 1, DP_S1_FEED_DOTS).unwrap();
        assert_eq!(&job[..5], &[0x10, 0xFF, 0x10, 0, 1]);
        assert_eq!(&job[5..17], &[0u8; 12]);
        assert_eq!(&job[17..21], &[0x10, 0xFF, 0xF1, 0x03]);
        assert_eq!(&job[21..29], &[0x1D, 0x76, 0x30, 0x00, 48, 0, 2, 0]);
        assert_eq!(job.len(), 21 + 8 + 48 * 2 + 3 + 4);
        assert_eq!(&job[job.len() - 7..job.len() - 4], &[0x1B, 0x4A, 112]);
        assert_eq!(&job[job.len() - 4..], &[0x10, 0xFF, 0xF1, 0x45]);
    }

    #[test]
    fn rejects_images_wider_than_the_head() {
        let img = MonoImage::filled(392, 1, 1);
        assert!(image_job(&img, 1, 112).is_err());
    }
}
