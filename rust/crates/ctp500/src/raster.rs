//! Monochrome raster images encoded as ESC/POS `GS v 0` bit images.
//!
//! The printer is 384 dots wide (`48` bytes per row). Pixels are supplied as
//! one byte per pixel: `0` = white, non-zero = black dot.
//!
//! ESC/POS packs each row **MSB-first** (bit 7 is the leftmost dot). Rows
//! narrower than a multiple of 8 are padded with white pixels.

/// A 1-byte-per-pixel monochrome image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonoImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl MonoImage {
    /// Create a white image.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0u8; width as usize * height as usize],
        }
    }

    /// Create from raw pixels. `pixels.len()` must be `width * height`.
    pub fn from_pixels(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        if pixels.len() != width as usize * height as usize {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Fill the whole image with one value (`0` white, non-zero black).
    pub fn filled(width: u32, height: u32, value: u8) -> Self {
        Self {
            width,
            height,
            pixels: vec![value; width as usize * height as usize],
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn bytes_per_row(&self) -> usize {
        (self.width as usize).div_ceil(8)
    }

    /// Number of bytes in the `GS v 0` raster payload (excluding the header).
    pub fn raster_data_len(&self) -> usize {
        self.bytes_per_row() * self.height as usize
    }

    /// Set one pixel; out-of-range coordinates are ignored.
    pub fn set(&mut self, x: u32, y: u32, value: u8) {
        if x < self.width && y < self.height {
            self.pixels[(y * self.width + x) as usize] = value;
        }
    }

    /// Pack one row MSB-first: bit 7 = leftmost dot.
    pub fn pack_row(&self, y: u32) -> Vec<u8> {
        let mut out = vec![0u8; self.bytes_per_row()];
        let row = &self.pixels[(y * self.width) as usize..((y + 1) * self.width) as usize];
        for (i, &p) in row.iter().enumerate() {
            if p != 0 {
                out[i / 8] |= 1 << (7 - (i % 8));
            }
        }
        out
    }
}

/// Pack an arbitrary row of 0/1 pixels MSB-first, with no width padding.
pub fn pack_row_msb(pixels: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; pixels.len().div_ceil(8)];
    for (i, &p) in pixels.iter().enumerate() {
        if p != 0 {
            out[i / 8] |= 1 << (7 - (i % 8));
        }
    }
    out
}

/// Encode a `GS v 0` raster bit-image command.
///
/// ```text
/// 1D 76 30 00  xL xH  yL yH  <row bytes, MSB-first>
/// ```
pub fn encode_gs_v0(img: &MonoImage) -> Vec<u8> {
    let x = img.bytes_per_row();
    let y = img.height as usize;
    assert!(x <= u16::MAX as usize, "image too wide");
    assert!(y <= u16::MAX as usize, "image too tall");

    let mut out = Vec::with_capacity(8 + img.raster_data_len());
    out.extend_from_slice(&[
        0x1D,
        0x76,
        0x30,
        0x00,
        (x & 0xFF) as u8,
        ((x >> 8) & 0xFF) as u8,
        (y & 0xFF) as u8,
        ((y >> 8) & 0xFF) as u8,
    ]);
    for row in 0..img.height {
        out.extend_from_slice(&img.pack_row(row));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msb_first_packing() {
        let mut row = [0u8; 8];
        row[0] = 1;
        assert_eq!(pack_row_msb(&row), vec![0x80]);
        row[7] = 1;
        assert_eq!(pack_row_msb(&row), vec![0x81]);
        assert_eq!(pack_row_msb(&[1u8; 8]), vec![0xFF]);
    }

    #[test]
    fn non_multiple_of_eight_is_padded() {
        let px = vec![1u8; 10];
        assert_eq!(pack_row_msb(&px), vec![0xFF, 0xC0]);
    }

    #[test]
    fn header_for_384x2() {
        let img = MonoImage::filled(384, 2, 1);
        let bytes = encode_gs_v0(&img);
        assert_eq!(&bytes[..8], &[0x1D, 0x76, 0x30, 0x00, 48, 0, 2, 0]);
        assert_eq!(bytes.len(), 8 + 48 * 2);
        assert!(bytes[8..].iter().all(|&b| b == 0xFF));
    }

    #[test]
    fn white_image_is_zero_bits() {
        let img = MonoImage::new(384, 1);
        let bytes = encode_gs_v0(&img);
        assert_eq!(bytes.len(), 8 + 48);
        assert!(bytes[8..].iter().all(|&b| b == 0));
    }

    #[test]
    fn set_pixel_round_trip() {
        let mut img = MonoImage::new(10, 1);
        img.set(0, 0, 1);
        assert_eq!(img.pack_row(0), vec![0x80, 0x00]);
    }
}
