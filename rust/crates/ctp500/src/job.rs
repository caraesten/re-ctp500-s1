//! High-level ESC/POS print jobs built with the `escpos` crate.

use ::escpos::printer::Printer;
use ::escpos::utils::Protocol;

use crate::escpos::{end_print, raster, start_print, Align, BufferDriver};
use crate::raster::MonoImage;

/// Error returned by job construction.
pub type JobError = ::escpos::errors::PrinterError;
pub type JobResult<T> = Result<T, JobError>;

/// Layout options for text jobs.
#[derive(Debug, Clone, Copy)]
pub struct TextOptions {
    pub align: Align,
    pub bold: bool,
    pub width_scale: u8,
    pub height_scale: u8,
    /// Lines fed after the text.
    pub feed_lines: u8,
}

impl Default for TextOptions {
    fn default() -> Self {
        Self {
            align: Align::Left,
            bold: false,
            width_scale: 1,
            height_scale: 1,
            feed_lines: 3,
        }
    }
}

fn new_printer() -> (Printer<BufferDriver>, BufferDriver) {
    let driver = BufferDriver::new();
    let printer = Printer::new(driver.clone(), Protocol::default(), None);
    (printer, driver)
}

/// Build a complete text job: init → layout → text → feed → end sequence.
pub fn text_job(text: &str, opts: TextOptions) -> JobResult<Vec<u8>> {
    let (mut p, driver) = new_printer();
    p.init()?.justify(opts.align.to_justify())?;

    if opts.bold {
        p.bold(true)?;
    }
    if opts.width_scale != 1 || opts.height_scale != 1 {
        p.size(opts.width_scale, opts.height_scale)?;
    }

    p.custom(&start_print())?;
    p.write(text)?;
    if !text.ends_with('\n') {
        p.feed()?;
    }
    if opts.feed_lines > 0 {
        p.feeds(opts.feed_lines)?;
    }
    p.custom(&end_print())?;
    p.print()?;
    Ok(driver.take())
}

/// Build a complete image job: init → start → raster → feed → end sequence.
pub fn image_job(img: &MonoImage, feed_lines: u8) -> JobResult<Vec<u8>> {
    let (mut p, driver) = new_printer();
    p.init()?;
    p.custom(&start_print())?;
    p.custom(&raster(img))?;
    if feed_lines > 0 {
        p.feeds(feed_lines)?;
    }
    p.custom(&end_print())?;
    p.print()?;
    Ok(driver.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{:02x}", b)).collect()
    }

    #[test]
    fn text_job_starts_with_init_and_ends_with_vendor_trailer() {
        let job = text_job(
            "Hi",
            TextOptions {
                align: Align::Center,
                feed_lines: 2,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(&job[..2], &[0x1B, 0x40]);
        assert!(job.windows(3).any(|w| w == b"\x1ba\x01"));
        assert!(job.windows(2).any(|w| w == b"Hi"));
        assert!(job.windows(4).any(|w| w == [0x1D, 0x49, 0xF0, 0x19]));
        assert!(job.ends_with(&[0x0A, 0x0A, 0x0A, 0x9A]));
        assert!(hex(&job).starts_with("1b40"));
    }

    #[test]
    fn image_job_has_start_raster_and_end() {
        let img = MonoImage::filled(384, 1, 1);
        let job = image_job(&img, 3).unwrap();
        assert_eq!(&job[..2], &[0x1B, 0x40]);
        assert!(job.windows(4).any(|w| w == [0x1D, 0x49, 0xF0, 0x19]));
        assert!(job
            .windows(8)
            .any(|w| w == [0x1D, 0x76, 0x30, 0x00, 48, 0, 1, 0]));
        assert!(job.ends_with(&[0x0A, 0x0A, 0x0A, 0x9A]));
    }
}
