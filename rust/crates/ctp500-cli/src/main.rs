//! CTP500 host tool: ESC/POS dump, job encoder, serial status/print.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use ctp500::job::TextOptions;
use ctp500::raster::MonoImage;
use ctp500::status::parse_status;
use ctp500::{device, escpos, image_job, text_job, Align};

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

fn print_bytes(name: &str, bytes: &[u8]) {
    println!("{:<24} {}", name, hex(bytes));
}

fn protocol_dump() {
    println!(
        "model: {} ({} dots, {} bytes/row)",
        device::MODEL,
        device::WIDTH_DOTS,
        device::BYTES_PER_ROW
    );
    println!(
        "BLE: svc {} write {} notify {} (advertised AF30)",
        device::BLE_SERVICE_UUID,
        device::BLE_WRITE_UUID,
        device::BLE_NOTIFY_UUID
    );
    println!(
        "SPP: {} channel {}",
        device::SPP_UUID,
        device::RFCOMM_CHANNEL
    );
    println!();
    print_bytes("status request", &escpos::status_request(3));
    print_bytes("start print", &escpos::start_print());
    print_bytes("end print", &escpos::end_print());
    println!();
    let black = MonoImage::filled(device::WIDTH_DOTS, 1, 1);
    print_bytes("raster 384x1 black", &escpos::raster(&black));
    println!();
    let job = text_job(
        "Hello CTP500",
        TextOptions {
            align: Align::Center,
            ..Default::default()
        },
    )
    .unwrap();
    println!("text job ({} bytes): {}", job.len(), hex(&job));
    println!();
    println!("live status example:");
    println!("  RX: HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,");
    println!(
        "  parsed: {:?}",
        parse_status(b"HV=V1.0A,SV=V1.30,VOLT=8321mv,DPI=384,")
    );
}

fn open_port(port: &str) -> std::io::Result<std::fs::File> {
    let _ = Command::new("stty")
        .args(["-F", port, "115200", "raw", "-echo", "-crtscts"])
        .status();
    OpenOptions::new().read(true).write(true).open(port)
}

/// Read from a file in a background thread so the CLI can time out.
fn spawn_reader(file: std::fs::File) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut file = file;
        let mut buf = [0u8; 1024];
        loop {
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    rx
}

fn read_for(rx: &mpsc::Receiver<Vec<u8>>, ms: u64) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_millis(ms);
    let mut out = Vec::new();
    while Instant::now() < deadline {
        let left = deadline.saturating_duration_since(Instant::now());
        if let Ok(chunk) = rx.recv_timeout(left.min(Duration::from_millis(100))) {
            out.extend_from_slice(&chunk);
        }
    }
    out
}

fn status_cmd(port: &str) {
    let file = match open_port(port) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("open {port} failed: {e}");
            std::process::exit(1);
        }
    };
    let mut writer = file.try_clone().unwrap();
    let rx = spawn_reader(file);

    let req = escpos::status_request(3);
    println!("TX {}", hex(&req));
    if let Err(e) = writer.write_all(&req).and_then(|_| writer.flush()) {
        eprintln!("write failed: {e}");
        std::process::exit(1);
    }

    let reply = read_for(&rx, 1500);
    if reply.is_empty() {
        println!("RX none (macOS /dev/cu RFCOMM inbound is unreliable; use BLE)");
        return;
    }
    println!("RX {}", hex(&reply));
    match parse_status(&reply) {
        Some(s) => println!("{s:#?}"),
        None => println!("not a status record"),
    }
}

fn text_cmd(args: &[String]) {
    if args.len() < 4 {
        eprintln!("usage: ctp500-cli text <port> <text> [left|center|right] [feed-lines]");
        std::process::exit(2);
    }
    let port = &args[2];
    let text = &args[3];
    let align = match args.get(4).map(|s| s.as_str()) {
        Some("center") => Align::Center,
        Some("right") => Align::Right,
        _ => Align::Left,
    };
    let feed = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(3);
    let job = text_job(
        text,
        TextOptions {
            align,
            feed_lines: feed,
            ..Default::default()
        },
    )
    .unwrap();

    let file = match open_port(port) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("open {port} failed: {e}");
            std::process::exit(1);
        }
    };
    let mut writer = file;
    println!("TX {} bytes", job.len());
    if let Err(e) = writer.write_all(&job).and_then(|_| writer.flush()) {
        eprintln!("write failed: {e}");
        std::process::exit(1);
    }
    println!("sent.");
}

fn image_cmd(args: &[String]) {
    if args.len() < 6 {
        eprintln!("usage: ctp500-cli image <port> <width> <height> <raw-file> [feed-lines]");
        std::process::exit(2);
    }
    let port = &args[2];
    let width: u32 = args[3].parse().unwrap();
    let height: u32 = args[4].parse().unwrap();
    let pixels = fs::read(&args[5]).unwrap();
    let feed: u8 = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(3);
    let Some(img) = MonoImage::from_pixels(width, height, pixels) else {
        eprintln!("pixel buffer is not width*height bytes");
        std::process::exit(2);
    };
    let job = image_job(&img, feed).unwrap();
    let mut writer = match open_port(port) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("open {port} failed: {e}");
            std::process::exit(1);
        }
    };
    println!("TX {} bytes", job.len());
    if let Err(e) = writer.write_all(&job).and_then(|_| writer.flush()) {
        eprintln!("write failed: {e}");
        std::process::exit(1);
    }
    println!("sent.");
}

fn raster_cmd(args: &[String]) {
    if args.len() < 6 {
        eprintln!("usage: ctp500-cli raster <width> <height> <raw-file> <out-file> [--job]");
        std::process::exit(2);
    }
    let width: u32 = args[1].parse().unwrap();
    let height: u32 = args[2].parse().unwrap();
    let pixels = fs::read(&args[3]).unwrap();
    let Some(img) = MonoImage::from_pixels(width, height, pixels) else {
        eprintln!("pixel buffer is not width*height bytes");
        std::process::exit(2);
    };
    let bytes = if args.get(5).map(|s| s.as_str()) == Some("--job") {
        image_job(&img, 3).unwrap()
    } else {
        escpos::raster(&img)
    };
    fs::write(&args[4], &bytes).unwrap();
    println!("wrote {} bytes to {}", bytes.len(), args[4]);
}

fn decode_status(args: &[String]) {
    let bytes: Vec<u8> = args[1..]
        .join(" ")
        .split_whitespace()
        .filter_map(|x| u8::from_str_radix(x, 16).ok())
        .collect();
    println!("raw: {}", hex(&bytes));
    match parse_status(&bytes) {
        Some(s) => println!("{s:#?}"),
        None => println!("not a status record"),
    }
}

fn send_file(args: &[String]) {
    if args.len() < 4 {
        eprintln!("usage: ctp500-cli send <port> <file>");
        std::process::exit(2);
    }
    let bytes = fs::read(&args[3]).unwrap();
    let mut writer = match open_port(&args[2]) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("open {} failed: {e}", args[2]);
            std::process::exit(1);
        }
    };
    writer.write_all(&bytes).unwrap();
    writer.flush().unwrap();
    println!("sent {} bytes to {}", bytes.len(), args[2]);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("protocol") | None => protocol_dump(),
        Some("status") => {
            let port = args
                .get(2)
                .cloned()
                .unwrap_or_else(|| "/dev/cu.CorePrint-85A8".into());
            status_cmd(&port);
        }
        Some("text") => text_cmd(&args),
        Some("image") => image_cmd(&args),
        Some("raster") => raster_cmd(&args),
        Some("decode-status") => decode_status(&args),
        Some("send") => send_file(&args),
        Some(other) => {
            eprintln!(
                "unknown command {other}; use protocol | status | text | image | raster | decode-status | send"
            );
            std::process::exit(2);
        }
    }
}
