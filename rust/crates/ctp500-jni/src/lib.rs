//! JNI bridge for Android.
//!
//! Kotlin owns the Bluetooth transport; these functions only build/parse
//! ESC/POS bytes using the same Rust core as the iOS C ABI.
//!
//! Native method names match `com.ctp500.CTP500`:
//! `nativeStatusRequest`, `nativeTextJob`, `nativeImageJob`,
//! `nativeParseStatusJson`.

use jni::objects::{JByteArray, JClass};
use jni::sys::{jbyte, jbyteArray, jint, jsize};
use jni::JNIEnv;

use ctp500::job::{image_job, text_job, TextOptions};
use ctp500::raster::MonoImage;
use ctp500::status::parse_status;
use ctp500::{escpos, Align};

fn to_java(env: &mut JNIEnv<'_>, bytes: &[u8]) -> jbyteArray {
    match env.byte_array_from_slice(bytes) {
        Ok(array) => array.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn read_bytes(env: &mut JNIEnv<'_>, array: &JByteArray<'_>) -> Option<Vec<u8>> {
    env.convert_byte_array(array).ok()
}

/// `byte[] nativeStatusRequest(byte channel)`
#[no_mangle]
pub extern "system" fn Java_com_ctp500_CTP500_nativeStatusRequest<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    channel: jbyte,
) -> jbyteArray {
    to_java(&mut env, &escpos::status_request(channel as u8))
}

/// `byte[] nativeTextJob(byte[] utf8, int align, boolean bold,
///                       int widthScale, int heightScale, int feedLines)`
#[no_mangle]
pub extern "system" fn Java_com_ctp500_CTP500_nativeTextJob<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    text: JByteArray<'local>,
    align: jint,
    bold: jni::sys::jboolean,
    width_scale: jint,
    height_scale: jint,
    feed_lines: jint,
) -> jbyteArray {
    let Some(bytes) = read_bytes(&mut env, &text) else {
        return std::ptr::null_mut();
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return std::ptr::null_mut();
    };
    let Some(align) = Align::from_u8(align as u8) else {
        return std::ptr::null_mut();
    };
    let opts = TextOptions {
        align,
        bold: bold != 0,
        width_scale: (width_scale as u8).clamp(1, 8),
        height_scale: (height_scale as u8).clamp(1, 8),
        feed_lines: feed_lines as u8,
    };
    match text_job(text, opts) {
        Ok(job) => to_java(&mut env, &job),
        Err(_) => std::ptr::null_mut(),
    }
}

/// `byte[] nativeImageJob(byte[] pixels, int width, int height, int feedLines)`
#[no_mangle]
pub extern "system" fn Java_com_ctp500_CTP500_nativeImageJob<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    pixels: JByteArray<'local>,
    width: jint,
    height: jint,
    feed_lines: jint,
) -> jbyteArray {
    let Some(pixels) = read_bytes(&mut env, &pixels) else {
        return std::ptr::null_mut();
    };
    let Some(img) = MonoImage::from_pixels(width as u32, height as u32, pixels) else {
        return std::ptr::null_mut();
    };
    match image_job(&img, feed_lines as u8) {
        Ok(job) => to_java(&mut env, &job),
        Err(_) => std::ptr::null_mut(),
    }
}

/// `String nativeParseStatusJson(byte[] data)` — returns `null` if not a status record.
#[no_mangle]
pub extern "system" fn Java_com_ctp500_CTP500_nativeParseStatusJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    data: JByteArray<'local>,
) -> jni::sys::jstring {
    let Some(bytes) = read_bytes(&mut env, &data) else {
        return std::ptr::null_mut();
    };
    let Some(status) = parse_status(&bytes) else {
        return std::ptr::null_mut();
    };
    let opt = |v: &Option<String>| match v {
        Some(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
        None => "null".to_string(),
    };
    let num = |v: Option<u32>| v.map(|n| n.to_string()).unwrap_or_else(|| "null".into());
    let json = format!(
        "{{\"hv\":{},\"sv\":{},\"volt_mv\":{},\"dpi\":{},\"raw\":\"{}\"}}",
        opt(&status.hv),
        opt(&status.sv),
        num(status.volt_mv),
        num(status.dpi),
        status.raw.replace('\\', "\\\\").replace('"', "\\\""),
    );
    match env.new_string(json) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Kept for linker sanity when building the cdylib outside Android.
#[allow(dead_code)]
fn _unused(_: jsize) {}
