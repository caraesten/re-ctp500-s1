import Foundation

/// Thin Swift wrapper over the Rust `ctp500-ffi` C ABI.
///
/// The Rust library owns ESC/POS command construction and status parsing;
/// Swift owns CoreBluetooth transport.
enum CTP500 {
    static var version: String {
        String(cString: ctp500_version())
    }

    /// Run the query-then-fill ABI convention without overlapping buffer access.
    private static func encode(
        _ call: (UnsafeMutablePointer<UInt8>?, Int) -> Int
    ) -> [UInt8]? {
        let need = call(nil, 0)
        guard need < 0 else { return nil }
        var buffer = [UInt8](repeating: 0, count: -need)
        let written = buffer.withUnsafeMutableBufferPointer {
            call($0.baseAddress, $0.count)
        }
        guard written > 0 else { return nil }
        return Array(buffer.prefix(written))
    }

    static func statusRequest(channel: UInt8 = 3) -> [UInt8] {
        encode { out, cap in
            ctp500_status_request_channel(channel, out, cap)
        } ?? []
    }

    /// `pixels`: one byte per dot, non-zero = black.
    static func imageJob(
        pixels: [UInt8],
        width: UInt32,
        height: UInt32,
        feedLines: UInt32 = 3
    ) -> [UInt8] {
        pixels.withUnsafeBufferPointer { input in
            encode { out, cap in
                ctp500_encode_image_job(
                    input.baseAddress, width, height, feedLines,
                    out, cap)
            } ?? []
        }
    }

    static func parseStatusJSON(_ data: [UInt8]) -> String? {
        data.withUnsafeBufferPointer { input -> String? in
            guard let bytes = encode({ out, cap in
                ctp500_parse_status_json(
                    input.baseAddress, data.count,
                    out, cap)
            }) else { return nil }
            return String(bytes: bytes, encoding: .utf8)
        }
    }

    static func blackRows(_ rows: Int, width: Int = 384) -> [UInt8] {
        imageJob(
            pixels: [UInt8](repeating: 1, count: width * rows),
            width: UInt32(width),
            height: UInt32(rows),
            feedLines: 3)
    }
}
