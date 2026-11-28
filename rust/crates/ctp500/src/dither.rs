//! Atkinson error-diffusion dithering for 8-bit grayscale images.

use crate::raster::MonoImage;

/// Atkinson dithering.
///
/// `gray` is one byte per pixel, `0` black … `255` white. The returned image
/// uses `1` for black dots and `0` for white dots.
///
/// Atkinson diffuses 6/8 of each pixel's error to six neighbours, so highlights
/// and shadows stay open instead of filling in.
pub fn atkinson(gray: &[u8], width: u32, height: u32) -> Option<MonoImage> {
    let len = width as usize * height as usize;
    if width == 0 || height == 0 || gray.len() != len {
        return None;
    }

    let mut work = gray.to_vec();
    let w = width as isize;
    let h = height as isize;

    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let old = work[idx] as i32;
            let new = if old < 128 { 0 } else { 255 };
            let err = old - new;
            work[idx] = new as u8;

            let delta = err / 8;
            for (dx, dy) in [(1, 0), (2, 0), (-1, 1), (0, 1), (1, 1), (0, 2)] {
                let nx = x + dx;
                let ny = y + dy;
                if nx >= 0 && nx < w && ny >= 0 && ny < h {
                    let i = (ny * w + nx) as usize;
                    let v = work[i] as i32 + delta;
                    work[i] = v.clamp(0, 255) as u8;
                }
            }
        }
    }

    let mut img = MonoImage::new(width, height);
    for (i, &v) in work.iter().enumerate() {
        if v < 128 {
            img.set((i as u32) % width, (i as u32) / width, 1);
        }
    }
    Some(img)
}

/// Floyd–Steinberg error diffusion.
///
/// Diffuses 100% of each pixel's error (7/16, 3/16, 5/16, 1/16). It retains
/// substantially more detail than Atkinson, at the cost of a denser, busier
/// dot pattern. This is the better default for photos on a 384-dot head.
pub fn floyd_steinberg(gray: &[u8], width: u32, height: u32) -> Option<MonoImage> {
    let len = width as usize * height as usize;
    if width == 0 || height == 0 || gray.len() != len {
        return None;
    }

    let mut work = gray.to_vec();
    let w = width as isize;
    let h = height as isize;

    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let old = work[idx] as i32;
            let new = if old < 128 { 0 } else { 255 };
            let err = old - new;
            work[idx] = new as u8;

            let mut add = |dx: isize, dy: isize, num: i32| {
                let nx = x + dx;
                let ny = y + dy;
                if nx >= 0 && nx < w && ny >= 0 && ny < h {
                    let i = (ny * w + nx) as usize;
                    let v = work[i] as i32 + err * num / 16;
                    work[i] = v.clamp(0, 255) as u8;
                }
            };
            add(1, 0, 7);
            add(-1, 1, 3);
            add(0, 1, 5);
            add(1, 1, 1);
        }
    }

    let mut img = MonoImage::new(width, height);
    for (i, &v) in work.iter().enumerate() {
        if v < 128 {
            img.set((i as u32) % width, (i as u32) / width, 1);
        }
    }
    Some(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_dimensions() {
        assert!(atkinson(&[], 0, 0).is_none());
        assert!(atkinson(&[0; 3], 2, 2).is_none());
    }

    #[test]
    fn mid_gray_becomes_regular_dots() {
        let img = atkinson(&[128; 16 * 16], 16, 16).unwrap();
        assert_eq!(img.width(), 16);
        assert_eq!(img.height(), 16);
        let black = img.pixels().iter().filter(|&&p| p != 0).count();
        assert!(black > 0 && black < 256, "black dots = {black}");
    }

    #[test]
    fn floyd_retains_detail_and_extremes() {
        let white = floyd_steinberg(&[255; 8 * 8], 8, 8).unwrap();
        assert!(white.pixels().iter().all(|&p| p == 0));
        let black = floyd_steinberg(&[0; 8 * 8], 8, 8).unwrap();
        assert!(black.pixels().iter().all(|&p| p != 0));
        let img = floyd_steinberg(&[128; 16 * 16], 16, 16).unwrap();
        let black = img.pixels().iter().filter(|&&p| p != 0).count();
        assert!(black > 0 && black < 256, "black dots = {black}");
    }

    #[test]
    fn all_white_and_all_black() {
        let white = atkinson(&[255; 8 * 8], 8, 8).unwrap();
        assert!(white.pixels().iter().all(|&p| p == 0));
        let black = atkinson(&[0; 8 * 8], 8, 8).unwrap();
        assert!(black.pixels().iter().all(|&p| p != 0));
    }
}
