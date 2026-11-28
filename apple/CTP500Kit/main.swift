import Foundation

// Minimal macOS example: ctp500 <port> status | text <string> | raster <rows>

let args = CommandLine.arguments

func usage() -> Never {
    FileHandle.standardError.write(Data("usage: ctp500 <port> status | text <string> | raster <rows>\n".utf8))
    exit(2)
}

guard args.count >= 3 else { usage() }
let port = args[1]
let command = args[2]

do {
    let transport = try SerialTransport(path: port)
    print("ctp500 \(CTP500.version) on \(port)")

    switch command {
    case "status":
        let request = CTP500.statusRequest(channel: 3)
        try transport.write(request)
        let reply = transport.read(timeoutMs: 1500)
        if reply.isEmpty {
            print("no reply (macOS RFCOMM inbound is unreliable; try iPhone BLE)")
        } else if let json = CTP500.parseStatusJSON(reply) {
            print(json)
        } else {
            print("not a status record: \(reply.map { String(format: "%02x", $0) }.joined(separator: " "))")
        }

    case "text":
        guard args.count >= 4 else { usage() }
        try transport.write(CTP500.textJob(args[3], align: .center, feedLines: 3))
        print("sent text job")

    case "raster":
        let rows = Int(args.count >= 4 ? args[3] : "3") ?? 3
        try transport.write(CTP500.blackRows(rows))
        print("sent raster job (\(rows) rows)")

    default:
        usage()
    }
} catch {
    FileHandle.standardError.write(Data("error: \(error)\n".utf8))
    exit(1)
}
