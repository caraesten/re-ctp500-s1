import Foundation
import Darwin

enum SerialError: Error, CustomStringConvertible {
    case open(String)
    case configure(String)
    case write(String)

    var description: String {
        switch self {
        case .open(let s): return "open failed: \(s)"
        case .configure(let s): return "configure failed: \(s)"
        case .write(let s): return "write failed: \(s)"
        }
    }
}

/// POSIX serial transport for macOS (`/dev/cu.CorePrint-85A8`).
///
/// macOS RFCOMM writes are reliable; inbound reads are unreliable in practice,
/// so `status` may time out. iPhone CoreBluetooth is the bidirectional path.
final class SerialTransport {
    private var fd: Int32 = -1

    init(path: String, baud: UInt = 115200) throws {
        fd = open(path, O_RDWR | O_NOCTTY | O_NONBLOCK)
        guard fd >= 0 else {
            throw SerialError.open(String(cString: strerror(errno)))
        }

        var t = termios()
        guard tcgetattr(fd, &t) == 0 else {
            throw SerialError.configure(String(cString: strerror(errno)))
        }
        cfmakeraw(&t)
        cfsetspeed(&t, speed_t(baud))
        t.c_cflag |= tcflag_t(CLOCAL | CREAD)
        t.c_cflag &= ~tcflag_t(CRTSCTS)
        guard tcsetattr(fd, TCSANOW, &t) == 0 else {
            throw SerialError.configure(String(cString: strerror(errno)))
        }
    }

    deinit {
        if fd >= 0 { close(fd) }
    }

    func write(_ bytes: [UInt8]) throws {
        var offset = 0
        while offset < bytes.count {
            let n = bytes.withUnsafeBytes { raw -> Int in
                Darwin.write(fd, raw.baseAddress!.advanced(by: offset), bytes.count - offset)
            }
            guard n > 0 else {
                throw SerialError.write(String(cString: strerror(errno)))
            }
            offset += n
        }
    }

    /// Read until `timeoutMs` elapses with no further bytes.
    func read(timeoutMs: Int32 = 1500) -> [UInt8] {
        var out = [UInt8]()
        let deadline = Date().addingTimeInterval(Double(timeoutMs) / 1000.0)

        while true {
            let remaining = Int32(max(0, deadline.timeIntervalSinceNow * 1000.0))
            if remaining == 0 { break }

            var pfd = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
            let rc = poll(&pfd, 1, remaining)
            if rc <= 0 { break }
            guard (pfd.revents & Int16(POLLIN)) != 0 else { break }

            var buf = [UInt8](repeating: 0, count: 1024)
            let n = buf.withUnsafeMutableBytes { raw -> Int in
                Darwin.read(fd, raw.baseAddress, 1024)
            }
            if n <= 0 { break }
            out += buf[0..<n]
        }
        return out
    }
}
