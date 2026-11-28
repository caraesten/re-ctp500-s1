import SwiftUI
import CoreBluetooth

// MARK: - Protocol helpers

func hex(_ b: [UInt8]) -> String {
    b.map { String(format: "%02x", $0) }.joined(separator: " ")
}

// MARK: - Model

final class ProbeModel: NSObject, ObservableObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    @Published var log: String = ""
    @Published var peripherals: [(CBPeripheral, Int)] = []
    @Published var connectedName: String = "-"

    var central: CBCentralManager!
    var peripheral: CBPeripheral?
    var writeChar: CBCharacteristic?
    var notifyChars: [CBCharacteristic] = []
    var allChars: [CBCharacteristic] = []
    var autoConnectTried = false
    var expectedServices = 0
    var charsDone = 0
    var probeStarted = false

    override init() {
        super.init()
        append("Rust ctp500 version \(CTP500.version)")
        central = CBCentralManager(delegate: self, queue: .main)
    }

    func append(_ s: String) {
        print(s)
        log += s + "\n"
        if log.count > 40_000 { log = String(log.suffix(30_000)) }
    }

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        append("central state = \(central.state.rawValue) (\(stateName(central.state)))")
        guard central.state == .poweredOn else { return }
        append("scanning for all peripherals…")
        central.scanForPeripherals(withServices: nil, options: [CBCentralManagerScanOptionAllowDuplicatesKey: false])
    }

    func stateName(_ s: CBManagerState) -> String {
        switch s {
        case .poweredOn: return "poweredOn"
        case .poweredOff: return "poweredOff"
        case .unauthorized: return "unauthorized"
        case .unsupported: return "unsupported"
        case .resetting: return "resetting"
        case .unknown: return "unknown"
        @unknown default: return "?"
        }
    }

    func centralManager(_ central: CBCentralManager,
                        didDiscover peripheral: CBPeripheral,
                        advertisementData: [String: Any],
                        rssi RSSI: NSNumber) {
        if !peripherals.contains(where: { $0.0.identifier == peripheral.identifier }) {
            peripherals.append((peripheral, RSSI.intValue))
            let name = peripheral.name ?? advertisementData[CBAdvertisementDataLocalNameKey] as? String ?? "(unnamed)"
            let svc = (advertisementData[CBAdvertisementDataServiceUUIDsKey] as? [CBUUID])?.map(\.uuidString) ?? []
            append("discovered: \(name) rssi=\(RSSI) id=\(peripheral.identifier) svc=\(svc)")
        }
        let name = peripheral.name ?? advertisementData[CBAdvertisementDataLocalNameKey] as? String ?? ""
        let upper = name.uppercased()
        let looksLikePrinter = upper.contains("HPRT") || upper.contains("PRINTER")
            || upper.contains("S1")
        if !autoConnectTried, looksLikePrinter {
            autoConnectTried = true
            append("auto-connecting to \(name)…")
            connect(peripheral)
        }
    }

    func connect(_ peripheral: CBPeripheral) {
        central.stopScan()
        peripheral.delegate = self
        self.peripheral = peripheral
        central.connect(peripheral, options: nil)
    }

    func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        connectedName = peripheral.name ?? peripheral.identifier.uuidString
        append("CONNECTED \(connectedName) id=\(peripheral.identifier)")
        peripheral.discoverServices(nil)
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        append("connect failed: \(error?.localizedDescription ?? "?")")
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) {
        append("DISCONNECTED \(peripheral.name ?? "?") err=\(error?.localizedDescription ?? "-")")
        writeChar = nil
        notifyChars = []
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        if let error { append("discoverServices error \(error)") }
        allChars = []
        notifyChars = []
        charsDone = 0
        probeStarted = false
        expectedServices = peripheral.services?.count ?? 0
        for s in peripheral.services ?? [] {
            append("service \(s.uuid)")
            peripheral.discoverCharacteristics(nil, for: s)
        }
    }

    func peripheral(_ peripheral: CBPeripheral,
                    didDiscoverCharacteristicsFor service: CBService,
                    error: Error?) {
        if let error { append("char error \(error)") }
        charsDone += 1
        for c in service.characteristics ?? [] {
            allChars.append(c)
            append("  char \(c.uuid) props=\(props(c.properties))")
            if c.properties.contains(.notify) || c.properties.contains(.indicate) {
                notifyChars.append(c)
                peripheral.setNotifyValue(true, for: c)
                append("    subscribed \(c.uuid)")
            }
            if c.properties.contains(.write) || c.properties.contains(.writeWithoutResponse) {
                if writeChar == nil || c.uuid == CBUUID(string: "FF02") {
                    writeChar = c
                }
            }
        }
        if charsDone >= expectedServices, !probeStarted {
            probeStarted = true
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) { self.probeAllTransports() }
        }
    }

    func props(_ p: CBCharacteristicProperties) -> String {
        var s: [String] = []
        if p.contains(.read) { s.append("read") }
        if p.contains(.write) { s.append("write") }
        if p.contains(.writeWithoutResponse) { s.append("writeNoRsp") }
        if p.contains(.notify) { s.append("notify") }
        if p.contains(.indicate) { s.append("indicate") }
        return s.joined(separator: ",")
    }

    func peripheral(_ peripheral: CBPeripheral,
                    didUpdateValueFor characteristic: CBCharacteristic,
                    error: Error?) {
        guard let data = characteristic.value else { return }
        let bytes = [UInt8](data)
        append("RX \(characteristic.uuid): \(hex(bytes))")
        if let json = CTP500.parseStatusJSON(bytes) {
            append("STATUS \(json)")
        }
    }

    func send(_ bytes: [UInt8], name: String, forceResponse: Bool = false) {
        guard let p = peripheral, let c = writeChar else {
            append("no write characteristic yet (\(name))")
            return
        }
        append("TX \(name) via \(c.uuid): \(hex(bytes))")
        let type: CBCharacteristicWriteType = (!forceResponse && c.properties.contains(.writeWithoutResponse)) ? .withoutResponse : .withResponse
        p.writeValue(Data(bytes), for: c, type: type)
    }

    func peripheral(_ peripheral: CBPeripheral,
                    didWriteValueFor characteristic: CBCharacteristic,
                    error: Error?) {
        if let error {
            append("WRITE ERROR \(characteristic.uuid): \(error.localizedDescription)")
        } else {
            append("write ack \(characteristic.uuid)")
        }
    }

    func sendVia(_ uuidString: String, _ bytes: [UInt8], name: String) {
        guard let p = peripheral else { return }
        guard let c = allChars.first(where: { $0.uuid.uuidString.caseInsensitiveCompare(uuidString) == .orderedSame }) else {
            append("no characteristic \(uuidString) for \(name)")
            return
        }
        append("TX \(name) via \(c.uuid): \(hex(bytes))")
        let type: CBCharacteristicWriteType = c.properties.contains(.writeWithoutResponse) ? .withoutResponse : .withResponse
        p.writeValue(Data(bytes), for: c, type: type)
    }

    func probeAllTransports() {
        append("=== probing each transport ===")
        let targets: [(String, String)] = [
            ("18F0", "2AF1"),
            ("FF00", "FF02"),
            ("E7810A71-73AE-499D-8C15-FAA9AEF0C3F2", "BEF8D6C9-9C21-4C9E-B632-BD58C1009F9F"),
            ("49535343-FE7D-4AE5-8FA9-9FAFD205E455", "49535343-8841-43F4-A8D4-ECBE34729BB3"),
        ]
        var delay = 0.0
        for (svc, uuid) in targets {
            let probes: [(String, [UInt8])] = [
                ("DLE EOT 1", [0x10, 0x04, 0x01]),
                ("RS G 3", [0x1E, 0x47, 0x03]),
                ("S1 status", [0x10, 0xFF, 0x40]),
            ]
            for (label, bytes) in probes {
                DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
                    self.sendVia(uuid, bytes, name: "\(label) on \(svc)")
                }
                delay += 1.0
            }
        }
    }

    func sendProbe() {
        probeAllTransports()
    }

    func dleEot() {
        send([0x10, 0x04, 0x01], name: "DLE EOT 1", forceResponse: true)
    }

    func escposStatusOnly(_ n: UInt8 = 3) {
        send(CTP500.statusRequest(channel: n), name: "status channel \(n)", forceResponse: true)
    }

    func escposPrint() {
        send(CTP500.blackRows(10), name: "Rust raster job (10 black rows)", forceResponse: true)
    }

    func rescan() {
        if let p = peripheral { central.cancelPeripheralConnection(p) }
        peripherals.removeAll()
        autoConnectTried = false
        central.scanForPeripherals(withServices: nil, options: nil)
        append("rescanning…")
    }
}

struct ContentView: View {
    @StateObject var m = ProbeModel()

    var body: some View {
        NavigationStack {
            VStack(spacing: 8) {
                Text("connected: \(m.connectedName)").font(.headline)
                HStack {
                    Button("Rescan") { m.rescan() }
                    Button("Probe") { m.sendProbe() }
                    Button("S1") { m.escposStatusOnly(1) }
                    Button("S2") { m.escposStatusOnly(2) }
                    Button("S3") { m.escposStatusOnly(3) }
                    Button("S4") { m.escposStatusOnly(4) }
                    Button("DLE EOT") { m.dleEot() }
                    Button("Raster") { m.escposPrint() }
                }.buttonStyle(.bordered)
                HStack {
                    Text("Probe sends the confirmed ESC/POS and S1 status queries.").font(.caption)
                }
                ScrollView(.horizontal) {
                    HStack {
                        ForEach(m.peripherals.indices, id: \.self) { i in
                            let p = m.peripherals[i]
                            Button("\(p.0.name ?? "?") \(p.1)") { m.connect(p.0) }
                                .buttonStyle(.bordered)
                        }
                    }
                }.frame(maxHeight: 44)
                ScrollView {
                    Text(m.log)
                        .font(.system(size: 10, design: .monospaced))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                }
            }
            .padding()
            .navigationTitle("CTP500 BLE Probe")
        }
    }
}

@main
struct CTP500ProbeApp: App {
    var body: some Scene {
        WindowGroup { ContentView() }
    }
}
