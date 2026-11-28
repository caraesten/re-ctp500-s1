//! C ABI for Swift (iOS/macOS) and Kotlin/JNI (Android) wrappers.
//!
//! Platform code owns the Bluetooth transport (CoreBluetooth / BluetoothSocket)
//! and passes bytes to these builders. All functions use the same calling
//! convention:
//!
//! * call with `cap == 0` (and `out == NULL`) to get `-(required_len)`,
//! * allocate that many bytes and call again,
//! * the return value is the number of bytes written, or a negative error.
//!
//! Errors: `-1` null pointer, `-2` buffer too small (returns `-required`),
//! `-3` invalid argument, `-4` encoding failure.

// These functions form a C ABI. Pointer validity is part of the C contract;
// every implementation checks nulls and lengths before dereferencing.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::slice;

use ctp500::dither::{atkinson, floyd_steinberg};
use ctp500::job::{image_job, text_job, TextOptions};
use ctp500::raster::MonoImage;
use ctp500::s1;
use ctp500::status::parse_status;
use ctp500::{escpos, Align};

const ERR_NULL: isize = -1;
const ERR_ARG: isize = -3;
const ERR_ENCODE: isize = -4;

unsafe fn as_slice<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if ptr.is_null() {
        if len == 0 {
            Some(&[])
        } else {
            None
        }
    } else {
        Some(slice::from_raw_parts(ptr, len))
    }
}

unsafe fn copy_out(bytes: &[u8], out: *mut u8, cap: usize) -> isize {
    if cap < bytes.len() {
        return -(bytes.len() as isize);
    }
    if out.is_null() {
        return if bytes.is_empty() { 0 } else { ERR_NULL };
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
    bytes.len() as isize
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// `RS G 3` status request bytes (`1E 47 03`).
#[no_mangle]
pub extern "C" fn ctp500_status_request(out: *mut u8, cap: usize) -> isize {
    unsafe { copy_out(&escpos::status_request(3), out, cap) }
}

/// `RS G n` status request for an explicit channel.
#[no_mangle]
pub extern "C" fn ctp500_status_request_channel(channel: u8, out: *mut u8, cap: usize) -> isize {
    unsafe { copy_out(&escpos::status_request(channel), out, cap) }
}

/// Build a complete text job.
///
/// `text` is UTF-8. `align`: 0 left, 1 center, 2 right. `scale` values are
/// clamped to 1..=8. `feed_lines` is 0..=255.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn ctp500_encode_text_job(
    text: *const u8,
    text_len: usize,
    align: u32,
    bold: u32,
    width_scale: u32,
    height_scale: u32,
    feed_lines: u32,
    out: *mut u8,
    cap: usize,
) -> isize {
    unsafe {
        let Some(bytes) = as_slice(text, text_len) else {
            return ERR_ARG;
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return ERR_ARG;
        };
        let Some(align) = Align::from_u8(align as u8) else {
            return ERR_ARG;
        };
        let opts = TextOptions {
            align,
            bold: bold != 0,
            width_scale: (width_scale as u8).clamp(1, 8),
            height_scale: (height_scale as u8).clamp(1, 8),
            feed_lines: feed_lines as u8,
        };
        match text_job(text, opts) {
            Ok(job) => copy_out(&job, out, cap),
            Err(_) => ERR_ENCODE,
        }
    }
}

/// Build a complete image job from a raw 1-byte-per-pixel buffer.
///
/// `pixels` must be `width * height` bytes; `0` = white, non-zero = black.
#[no_mangle]
pub extern "C" fn ctp500_encode_image_job(
    pixels: *const u8,
    width: u32,
    height: u32,
    feed_lines: u32,
    out: *mut u8,
    cap: usize,
) -> isize {
    unsafe {
        if width == 0 || height == 0 {
            return ERR_ARG;
        }
        let Some(raw) = as_slice(pixels, width as usize * height as usize) else {
            return ERR_ARG;
        };
        let Some(img) = MonoImage::from_pixels(width, height, raw.to_vec()) else {
            return ERR_ARG;
        };
        match image_job(&img, feed_lines as u8) {
            Ok(job) => copy_out(&job, out, cap),
            Err(_) => ERR_ENCODE,
        }
    }
}

/// Luck Jingle S1 status query (`10 FF 40`).
#[no_mangle]
pub extern "C" fn ctp500_s1_status_request(out: *mut u8, cap: usize) -> isize {
    unsafe { copy_out(&s1::status_request(), out, cap) }
}

/// Luck Jingle S1 density command (`10 FF 10 00 n`), `n` clamped to 0..=2.
#[no_mangle]
pub extern "C" fn ctp500_s1_density(level: u32, out: *mut u8, cap: usize) -> isize {
    unsafe { copy_out(&s1::density(level as u8), out, cap) }
}

/// Build one complete Luck Jingle S1 page:
/// density → wake → start → one full-page `GS v 0` raster → feed → stop.
///
/// One raster command per page is intentional: 255-row blocks produce visible
/// blank bands on this printer. `feed_dots` is clamped to `u16::MAX`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn ctp500_s1_image_job(
    pixels: *const u8,
    width: u32,
    height: u32,
    density: u32,
    feed_dots: u32,
    out: *mut u8,
    cap: usize,
) -> isize {
    unsafe {
        if width == 0 || height == 0 {
            return ERR_ARG;
        }
        let Some(raw) = as_slice(pixels, width as usize * height as usize) else {
            return ERR_ARG;
        };
        let Some(img) = MonoImage::from_pixels(width, height, raw.to_vec()) else {
            return ERR_ARG;
        };
        let feed = feed_dots.min(u16::MAX as u32) as u16;
        match s1::image_job(&img, density as u8, feed) {
            Ok(job) => copy_out(&job, out, cap),
            Err(_) => ERR_ARG,
        }
    }
}

/// Atkinson-dither a grayscale buffer into a 1-byte-per-pixel mono buffer.
///
/// `gray` is `width * height` bytes, `0` black … `255` white. The output has
/// one byte per dot: `0` white, `1` black. Use `ctp500_encode_image_job` on the
/// returned buffer to build a printable job.
#[no_mangle]
pub extern "C" fn ctp500_atkinson(
    gray: *const u8,
    width: u32,
    height: u32,
    out: *mut u8,
    cap: usize,
) -> isize {
    unsafe {
        if width == 0 || height == 0 {
            return ERR_ARG;
        }
        let Some(raw) = as_slice(gray, width as usize * height as usize) else {
            return ERR_ARG;
        };
        let Some(img) = atkinson(raw, width, height) else {
            return ERR_ARG;
        };
        copy_out(img.pixels(), out, cap)
    }
}

/// Floyd–Steinberg-dither a grayscale buffer into a 1-byte-per-pixel mono buffer.
///
/// Same input/output convention as `ctp500_atkinson`; recommended for photos.
#[no_mangle]
pub extern "C" fn ctp500_floyd_steinberg(
    gray: *const u8,
    width: u32,
    height: u32,
    out: *mut u8,
    cap: usize,
) -> isize {
    unsafe {
        if width == 0 || height == 0 {
            return ERR_ARG;
        }
        let Some(raw) = as_slice(gray, width as usize * height as usize) else {
            return ERR_ARG;
        };
        let Some(img) = floyd_steinberg(raw, width, height) else {
            return ERR_ARG;
        };
        copy_out(img.pixels(), out, cap)
    }
}

/// Parse a status response into JSON:
/// `{"hv":"V1.0A","sv":"V1.30","volt_mv":8321,"dpi":384,"raw":"…"}`.
///
/// Returns `0` if the bytes are not a status record, otherwise the JSON length.
#[no_mangle]
pub extern "C" fn ctp500_parse_status_json(
    data: *const u8,
    len: usize,
    out: *mut u8,
    cap: usize,
) -> isize {
    unsafe {
        let Some(bytes) = as_slice(data, len) else {
            return ERR_ARG;
        };
        let Some(status) = parse_status(bytes) else {
            return 0;
        };
        let opt = |v: &Option<String>| match v {
            Some(s) => format!("\"{}\"", json_escape(s)),
            None => "null".to_string(),
        };
        let num = |v: Option<u32>| match v {
            Some(n) => n.to_string(),
            None => "null".to_string(),
        };
        let json = format!(
            "{{\"hv\":{},\"sv\":{},\"volt_mv\":{},\"dpi\":{},\"raw\":\"{}\"}}",
            opt(&status.hv),
            opt(&status.sv),
            num(status.volt_mv),
            num(status.dpi),
            json_escape(&status.raw),
        );
        copy_out(json.as_bytes(), out, cap)
    }
}

/// Library version as a static NUL-terminated string.
#[no_mangle]
pub extern "C" fn ctp500_version() -> *const u8 {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_request_and_size_query() {
        assert_eq!(ctp500_status_request(std::ptr::null_mut(), 0), -3);
        let mut buf = [0u8; 3];
        assert_eq!(ctp500_status_request(buf.as_mut_ptr(), buf.len()), 3);
        assert_eq!(buf, [0x1E, 0x47, 0x03]);
    }

    #[test]
    fn text_job_query_then_fill() {
        let text = b"Hi";
        let need = ctp500_encode_text_job(
            text.as_ptr(),
            text.len(),
            0,
            0,
            1,
            1,
            0,
            std::ptr::null_mut(),
            0,
        );
        assert!(need < 0);
        let mut buf = vec![0u8; (-need) as usize];
        let n = ctp500_encode_text_job(
            text.as_ptr(),
            text.len(),
            0,
            0,
            1,
            1,
            0,
            buf.as_mut_ptr(),
            buf.len(),
        );
        assert_eq!(n as usize, buf.len());
        assert_eq!(&buf[..2], &[0x1B, 0x40]);
    }

    #[test]
    fn atkinson_query_then_fill() {
        let gray = [128u8; 16 * 16];
        let need = ctp500_atkinson(gray.as_ptr(), 16, 16, std::ptr::null_mut(), 0);
        assert!(need < 0);
        let mut buf = vec![0u8; (-need) as usize];
        let n = ctp500_atkinson(gray.as_ptr(), 16, 16, buf.as_mut_ptr(), buf.len());
        assert_eq!(n as usize, buf.len());
        assert!(buf.iter().any(|&p| p != 0));
    }

    #[test]
    fn floyd_query_then_fill() {
        let gray = [128u8; 16 * 16];
        let need = ctp500_floyd_steinberg(gray.as_ptr(), 16, 16, std::ptr::null_mut(), 0);
        assert!(need < 0);
        let mut buf = vec![0u8; (-need) as usize];
        let n = ctp500_floyd_steinberg(gray.as_ptr(), 16, 16, buf.as_mut_ptr(), buf.len());
        assert_eq!(n as usize, buf.len());
        assert!(buf.iter().any(|&p| p != 0));
    }

    #[test]
    fn s1_commands_query_then_fill() {
        let need = ctp500_s1_status_request(std::ptr::null_mut(), 0);
        assert_eq!(need, -3);
        let mut buf = [0u8; 3];
        assert_eq!(ctp500_s1_status_request(buf.as_mut_ptr(), buf.len()), 3);
        assert_eq!(buf, [0x10, 0xFF, 0x40]);

        let need = ctp500_s1_density(2, std::ptr::null_mut(), 0);
        assert_eq!(need, -5);
        let mut buf = [0u8; 5];
        assert_eq!(ctp500_s1_density(2, buf.as_mut_ptr(), buf.len()), 5);
        assert_eq!(buf, [0x10, 0xFF, 0x10, 0, 2]);
    }

    #[test]
    fn s1_image_job_query_then_fill() {
        let pixels = [1u8; 384 * 2];
        let need = ctp500_s1_image_job(
            pixels.as_ptr(),
            384,
            2,
            1,
            s1::DP_S1_FEED_DOTS as u32,
            std::ptr::null_mut(),
            0,
        );
        assert!(need < 0);
        let mut buf = vec![0u8; (-need) as usize];
        let n = ctp500_s1_image_job(
            pixels.as_ptr(),
            384,
            2,
            1,
            s1::DP_S1_FEED_DOTS as u32,
            buf.as_mut_ptr(),
            buf.len(),
        );
        assert_eq!(n as usize, buf.len());
        assert_eq!(&buf[..5], &[0x10, 0xFF, 0x10, 0, 1]);
        assert_eq!(&buf[buf.len() - 4..], &[0x10, 0xFF, 0xF1, 0x45]);
    }

    #[test]
    fn status_json() {
        let raw = b"HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,";
        let mut buf = [0u8; 256];
        let n = ctp500_parse_status_json(raw.as_ptr(), raw.len(), buf.as_mut_ptr(), buf.len());
        assert!(n > 0);
        let s = std::str::from_utf8(&buf[..n as usize]).unwrap();
        assert!(s.contains("\"volt_mv\":8321"));
        assert!(s.contains("\"hv\":\"V1.0A\""));
    }
}
