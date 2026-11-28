import SwiftUI
import PhotosUI
import CoreBluetooth

// MARK: - Dithering / image preparation

enum DitherMode: String, CaseIterable, Identifiable {
    case floydSteinberg
    case atkinson

    var id: String { rawValue }

    var label: String {
        switch self {
        case .floydSteinberg: return "Floyd–Steinberg"
        case .atkinson: return "Atkinson"
        }
    }
}

enum PrinterFamily: String {
    case unknown
    case ctp500
    case s1

    var label: String {
        switch self {
        case .unknown: return "auto"
        case .ctp500: return "CTP500"
        case .s1: return "S1"
        }
    }
}

enum ImagePipeline {
    static let printWidth = 384

    /// Normalize orientation and resize to the printer width, then return
    /// one-byte-per-pixel grayscale.
    static func grayscale(from image: UIImage, width: Int = printWidth) -> (pixels: [UInt8], width: Int, height: Int)? {
        let srcW = max(1, image.size.width)
        let srcH = max(1, image.size.height)
        let height = max(1, Int((srcH * CGFloat(width) / srcW).rounded()))
        let size = CGSize(width: width, height: height)

        let format = UIGraphicsImageRendererFormat.default()
        format.scale = 1
        format.opaque = true
        let renderer = UIGraphicsImageRenderer(size: size, format: format)
        let scaled = renderer.image { ctx in
            UIColor.white.setFill()
            ctx.fill(CGRect(origin: .zero, size: size))
            image.draw(in: CGRect(origin: .zero, size: size))
        }
        guard let cg = scaled.cgImage else { return nil }

        var gray = [UInt8](repeating: 255, count: width * height)
        let ok = gray.withUnsafeMutableBytes { raw -> Bool in
            guard let ctx = CGContext(
                data: raw.baseAddress,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width,
                space: CGColorSpaceCreateDeviceGray(),
                bitmapInfo: CGImageAlphaInfo.none.rawValue
            ) else { return false }
            ctx.interpolationQuality = .high
            ctx.setFillColor(gray: 1, alpha: 1)
            ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
            ctx.draw(cg, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        return ok ? (gray, width, height) : nil
    }

    /// Turn the Rust mono buffer into something SwiftUI can preview.
    static func previewImage(mono: [UInt8], width: Int, height: Int) -> UIImage? {
        var gray = mono.map { $0 == 0 ? UInt8(255) : UInt8(0) }
        guard let provider = CGDataProvider(data: Data(gray) as CFData) else { return nil }
        guard let cg = CGImage(
            width: width,
            height: height,
            bitsPerComponent: 8,
            bitsPerPixel: 8,
            bytesPerRow: width,
            space: CGColorSpaceCreateDeviceGray(),
            bitmapInfo: CGBitmapInfo(rawValue: 0),
            provider: provider,
            decode: nil,
            shouldInterpolate: false,
            intent: .defaultIntent
        ) else { return nil }
        gray.removeAll()
        return UIImage(cgImage: cg)
    }

    static func demoImage() -> UIImage {
        let size = CGSize(width: 384, height: 220)
        let format = UIGraphicsImageRendererFormat.default()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: size, format: format).image { ctx in
            UIColor.white.setFill()
            ctx.fill(CGRect(origin: .zero, size: size))
            for i in 0..<220 {
                let v = CGFloat(i) / 219.0
                UIColor(white: v, alpha: 1).setFill()
                ctx.fill(CGRect(x: 0, y: i, width: 160, height: 1))
            }
            UIColor.black.setFill()
            ctx.fill(CGRect(x: 176, y: 24, width: 180, height: 80))
            UIColor.white.setFill()
            ctx.cgContext.fillEllipse(in: CGRect(x: 200, y: 44, width: 100, height: 80))
            UIColor.black.setFill()
            for i in 0..<8 {
                ctx.fill(CGRect(x: 176 + CGFloat(i) * 22, y: 128, width: 12, height: 60))
            }
            let text = "CTP500 / S1" as NSString
            text.draw(at: CGPoint(x: 176, y: 196), withAttributes: [
                .font: UIFont.monospacedSystemFont(ofSize: 18, weight: .bold),
                .foregroundColor: UIColor.black,
            ])
        }
    }
}

// MARK: - Bluetooth printer

struct FoundPrinter: Identifiable {
    let id: UUID
    let name: String
    let rssi: Int
    let peripheral: CBPeripheral
}

final class PrintModel: NSObject, ObservableObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    @Published var printers: [FoundPrinter] = []
    @Published var connectedName = "—"
    @Published var transportName = "—"
    @Published var log = ""
    @Published var preview: UIImage?
    @Published var jobBytes = 0
    @Published var monoPixels: [UInt8] = []
    @Published var imageWidth = 0
    @Published var imageHeight = 0
    @Published var busy = false
    @Published var family: PrinterFamily = .unknown {
        didSet { redither() }
    }

    @Published var ditherMode: DitherMode = .floydSteinberg {
        didSet { redither() }
    }
    @Published var contrast: Double = 1.15 {
        didSet { redither() }
    }
    /// Luck Jingle S1 heat/density: 0 light, 1 medium, 2 dark.
    @Published var density: Int = 1 {
        didSet { redither() }
    }

    private var sourceGray: [UInt8] = []
    private var sourceWidth = 0
    private var sourceHeight = 0

    var central: CBCentralManager!
    var peripheral: CBPeripheral?
    var writeChar: CBCharacteristic?
    var notifyChars: [CBCharacteristic] = []
    var servicesPending = 0

    var txQueue: [Data] = []
    var txBusy = false
    var autoConnectTried = false
    var transportChosen = false

    // S1 completion can arrive before the stop command is sent. Replies are
    // discarded just before the final raster chunk, then any `OK`/`AA` from
    // that point through the stop command completes the job.
    var s1ClearAt = 0
    var s1ChunkIndex = 0
    var s1AwaitCompletion = false
    var s1CompletionSeen = false
    var s1CompletionTimer: DispatchWorkItem?
    var s1PacketLimit: Int?
    var s1Credits = 0

    override init() {
        super.init()
        append("ctp500 \(CTP500.version)")
        central = CBCentralManager(delegate: self, queue: .main)
    }

    func append(_ s: String) {
        print(s)
        log += s + "\n"
        if log.count > 60_000 { log = String(log.suffix(40_000)) }
    }

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        append("central \(central.state.rawValue)")
        guard central.state == .poweredOn else { return }
        printers.removeAll()
        central.scanForPeripherals(withServices: nil,
                                   options: [CBCentralManagerScanOptionAllowDuplicatesKey: false])
        append("scanning…")
    }

    func centralManager(_ central: CBCentralManager, didDiscover peripheral: CBPeripheral,
                        advertisementData: [String: Any], rssi RSSI: NSNumber) {
        guard let name = peripheral.name, !name.isEmpty else { return }
        let rssi = RSSI.intValue
        if let i = printers.firstIndex(where: { $0.id == peripheral.identifier }) {
            printers[i] = FoundPrinter(id: peripheral.identifier, name: name, rssi: rssi, peripheral: peripheral)
        } else {
            printers.append(FoundPrinter(id: peripheral.identifier, name: name, rssi: rssi, peripheral: peripheral))
        }
        printers.sort { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }

        let env = ProcessInfo.processInfo.environment
        if !autoConnectTried, let target = env["AUTO_TARGET"], !target.isEmpty,
           name.localizedCaseInsensitiveContains(target) {
            autoConnectTried = true
            append("AUTO_TARGET matched \(name)")
            connect(peripheral)
        }
    }

    func connect(_ p: CBPeripheral) {
        central.stopScan()
        if let old = peripheral, old.state != .disconnected {
            central.cancelPeripheralConnection(old)
        }
        peripheral = p
        p.delegate = self
        connectedName = "connecting to \(p.name ?? "?")…"
        transportName = "—"
        writeChar = nil
        notifyChars.removeAll()
        txQueue.removeAll()
        txBusy = false
        resetS1JobState()
        resetS1Flow()
        transportChosen = false
        family = .unknown
        central.connect(p, options: nil)
    }

    func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        connectedName = peripheral.name ?? "connected"
        append("connected \(connectedName)")
        peripheral.discoverServices(nil)
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral,
                        error: Error?) {
        append("connect failed: \(error?.localizedDescription ?? "?")")
        connectedName = "—"
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral,
                        error: Error?) {
        append("disconnected \(peripheral.name ?? "?")")
        connectedName = "—"
        transportName = "—"
        writeChar = nil
        notifyChars.removeAll()
        txQueue.removeAll()
        txBusy = false
        resetS1JobState()
        resetS1Flow()
        busy = false
        transportChosen = false
        family = .unknown
    }

    func resetS1JobState() {
        s1CompletionTimer?.cancel()
        s1CompletionTimer = nil
        s1ClearAt = 0
        s1ChunkIndex = 0
        s1AwaitCompletion = false
        s1CompletionSeen = false
    }

    func resetS1Flow() {
        s1PacketLimit = nil
        s1Credits = 0
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        guard let services = peripheral.services else { return }
        servicesPending = services.count
        append("services: \(services.map { $0.uuid.uuidString }.joined(separator: ", "))")
        for s in services {
            peripheral.discoverCharacteristics(nil, for: s)
        }
    }

    func peripheral(_ peripheral: CBPeripheral,
                    didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        guard let chars = service.characteristics else { return }
        for c in chars where c.properties.contains(.notify) || c.properties.contains(.indicate) {
            notifyChars.append(c)
            peripheral.setNotifyValue(true, for: c)
        }
        append("\(service.uuid.uuidString): \(chars.map { "\($0.uuid.uuidString)[\(props($0.properties))]" }.joined(separator: " "))")
        servicesPending -= 1
        if servicesPending <= 0 {
            chooseTransport(peripheral)
        }
    }

    func props(_ p: CBCharacteristicProperties) -> String {
        var s: [String] = []
        if p.contains(.read) { s.append("r") }
        if p.contains(.write) { s.append("w") }
        if p.contains(.writeWithoutResponse) { s.append("wn") }
        if p.contains(.notify) { s.append("n") }
        if p.contains(.indicate) { s.append("i") }
        return s.joined(separator: ",")
    }

    func chooseTransport(_ p: CBPeripheral) {
        guard !transportChosen else { return }
        transportChosen = true
        let services = p.services ?? []
        func find(_ servicePrefix: String, _ charPrefix: String) -> (CBService, CBCharacteristic)? {
            for s in services where s.uuid.uuidString.uppercased().hasPrefix(servicePrefix) {
                if let c = s.characteristics?.first(where: {
                    $0.uuid.uuidString.uppercased().hasPrefix(charPrefix) &&
                    ($0.properties.contains(.write) || $0.properties.contains(.writeWithoutResponse))
                }) {
                    return (s, c)
                }
            }
            return nil
        }

        // S1 exposes a transparent UART on FF00/FF02; its FF03 notify channel
        // acknowledges writes. CTP500 uses the ISSC/BM70 UART.
        var chosen: (CBService, CBCharacteristic)?
        var label = ""
        if let x = find("FF00", "FF02") {
            chosen = x; label = "S1 FF00/FF02"; family = .s1
        } else if let x = find("49535343-FE7D", "49535343-8841") {
            chosen = x; label = "ISSC/BM70 8841"; family = .ctp500
        } else if let x = find("E7810A71", "BEF8D6C9") {
            chosen = x; label = "E7810A71/BEF8D6C9"; family = .ctp500
        } else if let x = find("18F0", "2AF1") {
            chosen = x; label = "18F0/2AF1"; family = .ctp500
        }

        if let (_, c) = chosen {
            writeChar = c
            transportName = label
            append("using \(label) → \(c.uuid.uuidString)")
            if let ff03 = notifyChars.first(where: { $0.uuid.uuidString.uppercased().hasPrefix("FF03") }) {
                append("status notify on FF03")
                _ = ff03
            }
            if ProcessInfo.processInfo.environment["AUTO_PRINT"] == "1" {
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) {
                    self.append("AUTO_PRINT: demo image")
                    self.printTestPattern()
                }
            }
        } else {
            transportName = "no writable UART found"
            append("no writable UART found")
        }
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic,
                    error: Error?) {
        guard let data = characteristic.value, !data.isEmpty else { return }
        let hex = data.map { String(format: "%02x", $0) }.joined(separator: " ")
        append("RX \(characteristic.uuid.uuidString): \(hex)")

        guard family == .s1 else { return }
        let uuid = characteristic.uuid.uuidString.uppercased()
        if uuid.hasPrefix("FF03") {
            // FF03 is flow control, never a reply: 01 NN adds credits and
            // 02 LL HH sets the maximum packet payload.
            if data.count >= 2, data[data.startIndex] == 0x01 {
                let added = Int(data[data.startIndex + 1])
                s1Credits = min(255, s1Credits + added)
                append("S1 credits +\(added) (total \(s1Credits))")
                pump()
            } else if data.count >= 3, data[data.startIndex] == 0x02 {
                s1PacketLimit = Int(data[data.startIndex + 1]) |
                    (Int(data[data.startIndex + 2]) << 8)
                append("S1 packet limit \(s1PacketLimit ?? 0)")
            }
            return
        }
        if let problem = s1PrinterError(data) {
            finishS1Failure(problem)
            return
        }
        if s1AwaitCompletion, isS1Completion(data) {
            s1CompletionSeen = true
            append("S1 completion reply")
            if txQueue.isEmpty, !txBusy { finishS1Success() }
        }
    }

    /// `FF01` error replies used by the vendor SDK.
    func s1PrinterError(_ data: Data) -> String? {
        guard data.count == 2, data[data.startIndex] == 0xFF else { return nil }
        switch data[data.startIndex + 1] {
        case 0x01: return "S1 out of paper"
        case 0x02: return "S1 cover open"
        case 0x03, 0x13: return "S1 overheated"
        case 0x04: return "S1 battery low"
        default: return nil
        }
    }

    /// `OK`, or a lone `0xAA` on some firmware. With one raster command this
    /// can arrive before `10 FF F1 45`; the stop itself may get no reply.
    func isS1Completion(_ data: Data) -> Bool {
        data == Data([0xAA]) || data.range(of: Data("OK".utf8)) != nil
    }

    func startS1CompletionTimer() {
        guard s1CompletionTimer == nil else { return }
        let item = DispatchWorkItem { [weak self] in
            self?.finishS1Failure("timed out waiting for S1 print completion")
        }
        s1CompletionTimer = item
        DispatchQueue.main.asyncAfter(deadline: .now() + 90, execute: item)
    }

    func finishS1Success() {
        resetS1JobState()
        txQueue.removeAll()
        txBusy = false
        busy = false
        append("S1 print complete")
    }

    func finishS1Failure(_ message: String) {
        resetS1JobState()
        txQueue.removeAll()
        txBusy = false
        busy = false
        append("S1 error: \(message)")
    }

    func peripheral(_ peripheral: CBPeripheral, didWriteValueFor characteristic: CBCharacteristic,
                    error: Error?) {
        if let error {
            append("write error: \(error.localizedDescription)")
            if family == .s1 {
                finishS1Failure("write error: \(error.localizedDescription)")
                return
            }
            txQueue.removeAll()
            busy = false
        }
        txBusy = false
        pump()
    }

    func load(_ image: UIImage) {
        guard let (gray, w, h) = ImagePipeline.grayscale(from: image) else {
            append("could not read image")
            return
        }
        sourceGray = gray
        sourceWidth = w
        sourceHeight = h
        redither()
    }

    /// Re-run contrast + dithering whenever a quality control changes.
    func redither() {
        guard !sourceGray.isEmpty, sourceWidth > 0, sourceHeight > 0 else { return }
        var gray = sourceGray
        if abs(contrast - 1.0) > 0.001 {
            for i in gray.indices {
                let v = (Double(gray[i]) - 128.0) * contrast + 128.0
                gray[i] = UInt8(max(0, min(255, v.rounded())))
            }
        }
        let mono: [UInt8]?
        switch ditherMode {
        case .floydSteinberg:
            mono = CTP500.floydSteinberg(gray: gray,
                                         width: UInt32(sourceWidth),
                                         height: UInt32(sourceHeight))
        case .atkinson:
            mono = CTP500.atkinson(gray: gray,
                                   width: UInt32(sourceWidth),
                                   height: UInt32(sourceHeight))
        }
        guard let mono,
              let preview = ImagePipeline.previewImage(mono: mono,
                                                       width: sourceWidth,
                                                       height: sourceHeight) else {
            append("dithering failed")
            return
        }
        let job = currentJob(pixels: mono, width: sourceWidth, height: sourceHeight)
        monoPixels = mono
        imageWidth = sourceWidth
        imageHeight = sourceHeight
        self.preview = preview
        jobBytes = job.count
        append("dithered \(sourceWidth)×\(sourceHeight) · \(ditherMode.label) · contrast \(String(format: "%.2f", contrast)) → \(job.count) bytes")
    }

    func currentJob(pixels: [UInt8], width: Int, height: Int) -> [UInt8] {
        if family == .s1 {
            return CTP500.s1ImageJob(
                pixels: pixels,
                width: UInt32(width),
                height: UInt32(height),
                density: UInt32(density),
                feedDots: 112)
        }
        return CTP500.imageJob(
            pixels: pixels,
            width: UInt32(width),
            height: UInt32(height),
            feedLines: 3)
    }

    func printPreview() {
        guard !monoPixels.isEmpty else { append("choose an image first"); return }
        guard let p = peripheral, let c = writeChar else { append("connect to a printer first"); return }
        let job = currentJob(pixels: monoPixels, width: imageWidth, height: imageHeight)
        if family == .s1 {
            sendS1(job, to: p, char: c)
        } else {
            send(job, to: p, char: c)
        }
    }

    func printTestPattern() {
        load(ImagePipeline.demoImage())
        printPreview()
    }

    func chunk(_ bytes: [UInt8], maxLen: Int) -> [Data] {
        var out: [Data] = []
        var offset = 0
        while offset < bytes.count {
            let end = min(offset + maxLen, bytes.count)
            out.append(Data(bytes[offset..<end]))
            offset = end
        }
        return out
    }

    func send(_ bytes: [UInt8], to p: CBPeripheral, char c: CBCharacteristic) {
        guard !bytes.isEmpty else { return }
        resetS1JobState()
        let maxLen = max(20, min(180, p.maximumWriteValueLength(for: .withResponse)))
        txQueue = chunk(bytes, maxLen: maxLen)
        busy = true
        append("TX \(bytes.count) bytes in \(txQueue.count) chunks → \(c.uuid.uuidString)")
        txBusy = false
        pump()
    }

    /// Send the whole S1 page, including `10 FF F1 45`. Replies are discarded
    /// just before the last raster chunk: with one full-page `GS v 0`, the
    /// printer can answer `OK` before stop is sent and stop may get no reply.
    func sendS1(_ bytes: [UInt8], to p: CBPeripheral, char c: CBCharacteristic) {
        let rasterStart = 21 // density(5) + wake(12) + enable(4)
        guard bytes.count > rasterStart + 8 + 4 else { return }
        s1CompletionTimer?.cancel()
        s1CompletionTimer = nil
        let negotiated = max(20, p.maximumWriteValueLength(for: .withResponse))
        let maxLen = max(20, min(negotiated, s1PacketLimit ?? negotiated))
        let chunks = chunk(bytes, maxLen: maxLen)

        let widthBytes = Int(bytes[rasterStart + 4]) |
            (Int(bytes[rasterStart + 5]) << 8)
        let rows = Int(bytes[rasterStart + 6]) |
            (Int(bytes[rasterStart + 7]) << 8)
        let rasterEnd = rasterStart + 8 + widthBytes * rows
        guard rasterEnd <= bytes.count, !chunks.isEmpty else {
            append("S1 job bytes are malformed")
            return
        }
        let clearAt = min(chunks.count - 1, (rasterEnd - 1) / maxLen)

        txQueue = chunks
        s1ClearAt = clearAt
        s1ChunkIndex = 0
        s1AwaitCompletion = false
        s1CompletionSeen = false
        busy = true
        append("TX S1 \(bytes.count) bytes (\(chunks.count) chunks, packet \(maxLen), clear before chunk \(clearAt)) → \(c.uuid.uuidString)")
        txBusy = false
        pump()
    }

    func pump() {
        guard !txBusy else { return }
        guard let p = peripheral, let c = writeChar else { return }

        if txQueue.isEmpty {
            if family == .s1 {
                if s1AwaitCompletion {
                    if s1CompletionSeen {
                        finishS1Success()
                    } else {
                        startS1CompletionTimer()
                    }
                } else if busy {
                    finishS1Failure("S1 job ended before the completion phase")
                }
            } else {
                busy = false
            }
            return
        }

        if family == .s1, s1ChunkIndex == s1ClearAt {
            // Drop earlier body/block replies, but never clear between the
            // final raster chunk and stop: that is where completion arrives.
            s1CompletionSeen = false
            s1AwaitCompletion = true
            append("S1: replies cleared before last raster chunk")
        }

        let data = txQueue.removeFirst()
        s1ChunkIndex += 1
        txBusy = true
        p.writeValue(data, for: c, type: .withResponse)
    }

    func rescan() {
        if let p = peripheral { central.cancelPeripheralConnection(p) }
        peripheral = nil
        writeChar = nil
        connectedName = "—"
        transportName = "—"
        printers.removeAll()
        central.scanForPeripherals(withServices: nil, options: nil)
        append("rescanning…")
    }
}

// MARK: - UI

struct ContentView: View {
    @StateObject var model = PrintModel()
    @State private var pickerItem: PhotosPickerItem?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    HStack {
                        Circle().fill(model.writeChar == nil ? .orange : .green).frame(width: 10, height: 10)
                        Text(model.connectedName).font(.headline)
                        Spacer()
                        Text(model.transportName).font(.caption).foregroundStyle(.secondary)
                    }

                    HStack {
                        PhotosPicker("Choose image", selection: $pickerItem, matching: .images)
                            .buttonStyle(.borderedProminent)
                        Button("Demo") { model.load(ImagePipeline.demoImage()) }
                            .buttonStyle(.bordered)
                        Button("Print") { model.printPreview() }
                            .buttonStyle(.borderedProminent)
                            .disabled(model.monoPixels.isEmpty || model.writeChar == nil || model.busy)
                    }

                    if let preview = model.preview {
                        Image(uiImage: preview)
                            .resizable()
                            .interpolation(.none)
                            .scaledToFit()
                            .frame(maxHeight: 260)
                            .frame(maxWidth: .infinity)
                            .background(Color.white)
                            .border(Color.gray.opacity(0.3))
                        Text("\(model.family.label) · \(model.ditherMode.label) · contrast \(String(format: "%.2f", model.contrast))" +
                             (model.family == .s1 ? " · density \(model.density)" : "") +
                             " · \(model.imageWidth)×\(model.imageHeight) dots · \(model.jobBytes) bytes")
                            .font(.caption2).foregroundStyle(.secondary)
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        Picker("Dither", selection: $model.ditherMode) {
                            ForEach(DitherMode.allCases) { mode in
                                Text(mode.label).tag(mode)
                            }
                        }
                        .pickerStyle(.segmented)
                        HStack {
                            Text("Contrast").font(.caption)
                            Slider(value: $model.contrast, in: 0.8...2.0, step: 0.05)
                            Text(String(format: "%.2f", model.contrast))
                                .font(.caption.monospacedDigit())
                                .frame(width: 38, alignment: .trailing)
                        }
                        if model.family == .s1 {
                            Picker("S1 density", selection: $model.density) {
                                Text("Light").tag(0)
                                Text("Medium").tag(1)
                                Text("Dark").tag(2)
                            }
                            .pickerStyle(.segmented)
                        }
                    }

                    Divider()
                    Text("Printers").font(.headline)
                    if model.printers.isEmpty {
                        Text("Scanning…").font(.caption).foregroundStyle(.secondary)
                    }
                    ForEach(model.printers) { p in
                        Button {
                            model.connect(p.peripheral)
                        } label: {
                            HStack {
                                Text(p.name)
                                Spacer()
                                Text("\(p.rssi) dBm").font(.caption).foregroundStyle(.secondary)
                            }
                        }
                        .buttonStyle(.bordered)
                    }

                    HStack {
                        Button("Rescan") { model.rescan() }
                        Button("Test pattern") { model.printTestPattern() }
                            .disabled(model.writeChar == nil || model.busy)
                    }
                    .buttonStyle(.bordered)

                    Text(model.log)
                        .font(.system(size: 9, design: .monospaced))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                }
                .padding()
            }
            .navigationTitle("Thermal Image Print")
            .onChange(of: pickerItem) { _, item in
                guard let item else { return }
                Task {
                    if let data = try? await item.loadTransferable(type: Data.self),
                       let image = UIImage(data: data) {
                        await MainActor.run { model.load(image) }
                    }
                }
            }
        }
    }
}

@main
struct ImagePrintApp: App {
    var body: some Scene {
        WindowGroup { ContentView() }
    }
}
