import Foundation

/// Thin Swift wrapper over the Rust `ctp500-ffi` C ABI.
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

    /// Atkinson-dither 8-bit grayscale (`0` black, `255` white) into
    /// one byte per dot (`0` white, `1` black).
    static func atkinson(gray: [UInt8], width: UInt32, height: UInt32) -> [UInt8]? {
        gray.withUnsafeBufferPointer { input in
            encode { out, cap in
                ctp500_atkinson(input.baseAddress, width, height, out, cap)
            }
        }
    }

    /// Floyd–Steinberg dithering; retains more photo detail than Atkinson.
    static func floydSteinberg(gray: [UInt8], width: UInt32, height: UInt32) -> [UInt8]? {
        gray.withUnsafeBufferPointer { input in
            encode { out, cap in
                ctp500_floyd_steinberg(input.baseAddress, width, height, out, cap)
            }
        }
    }

    /// Complete ESC/POS label job: init → start → raster → feed → end.
    static func imageJob(
        pixels: [UInt8],
        width: UInt32,
        height: UInt32,
        feedLines: UInt32 = 3
    ) -> [UInt8] {
        pixels.withUnsafeBufferPointer { input in
            encode { out, cap in
                ctp500_encode_image_job(
                    input.baseAddress, width, height, feedLines, out, cap)
            } ?? []
        }
    }

    /// Luck Jingle S1 page: density → wake → start → one full-page raster
    /// → 112-dot feed → stop. Do not split the raster into 255-row blocks;
    /// that produces visible blank bands on the S1.
    static func s1ImageJob(
        pixels: [UInt8],
        width: UInt32,
        height: UInt32,
        density: UInt32 = 1,
        feedDots: UInt32 = 112
    ) -> [UInt8] {
        pixels.withUnsafeBufferPointer { input in
            encode { out, cap in
                ctp500_s1_image_job(
                    input.baseAddress, width, height, density, feedDots, out, cap)
            } ?? []
        }
    }
}
