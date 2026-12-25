import QingYuCore
import Foundation
import AVFoundation

enum MicrophonePermissionState {
    case authorized
    case notDetermined
    case denied

    var title: String {
        switch self {
        case .authorized: return uiText("已授权")
        case .notDetermined: return uiText("未申请")
        case .denied: return uiText("已拒绝")
        }
    }
}

enum RecorderError: LocalizedError {
    case permissionDenied
    case failedToStart

    var errorDescription: String? {
        switch self {
        case .permissionDenied:
            return uiText("尚未获得麦克风权限，请在「权限与隐私」或系统设置中授权后再录音。")
        case .failedToStart:
            return uiText("无法启动麦克风录音，请检查当前默认输入设备。")
        }
    }
}

@MainActor
final class AudioRecorder: ObservableObject {
    @Published private(set) var isRecording = false
    @Published private(set) var elapsedSeconds: TimeInterval = 0
    @Published private(set) var levels: [CGFloat] = Array(repeating: 0.12, count: 24)

    private var recorder: AVAudioRecorder?
    private(set) var currentURL: URL?
    private var startedAt: Date?
    private var meterTimer: Timer?
    private var stalledSamples = 0
    /// macOS ended the recording by itself: the device disappeared, the disk is full, or encoding failed.
    var onInterrupted: (() -> Void)?

    nonisolated static let folder = FileManager.default.temporaryDirectory.appendingPathComponent("qingyu-audio", isDirectory: true)

    /// Recordings that a crash, a power cut or quitting left behind. Expired files and those from private apps are deleted.
    nonisolated static func leftovers(in folder: URL = folder, now: Date = Date()) -> [(url: URL, durationMs: Int)] {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        return files.compactMap { url -> (url: URL, durationMs: Int, date: Date)? in
            if url.lastPathComponent.hasPrefix("private-"), url.pathExtension == "wav" {
                try? FileManager.default.removeItem(at: url)
                return nil
            }
            guard url.lastPathComponent.hasPrefix("rec-"), url.pathExtension == "wav",
                  let date = try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate else { return nil }
            repairHeader(of: url)
            guard now.timeIntervalSince(date) < 7 * 86_400, let seconds = duration(of: url), seconds >= 0.25 else {
                try? FileManager.default.removeItem(at: url)
                return nil
            }
            return (url, Int(seconds * 1000), date)
        }
        .sorted { $0.date < $1.date }
        .map { ($0.url, $0.durationMs) }
    }

    /// What the file really holds, which is less than the elapsed time after an interruption.
    nonisolated static func duration(of url: URL) -> TimeInterval? {
        guard let file = try? AVAudioFile(forReading: url), file.fileFormat.sampleRate > 0 else { return nil }
        return Double(file.length) / file.fileFormat.sampleRate
    }

    /// The sizes in a WAV header are only written when recording stops normally.
    nonisolated static func repairHeader(of url: URL) {
        guard let file = try? FileHandle(forUpdating: url) else { return }
        defer { try? file.close() }
        func read(_ offset: UInt64, _ count: Int) -> Data? {
            guard (try? file.seek(toOffset: offset)) != nil, let data = try? file.read(upToCount: count),
                  data.count == count else { return nil }
            return data
        }
        func write(_ value: UInt64, at offset: UInt64) {
            let size = UInt32(clamping: value)
            guard (try? file.seek(toOffset: offset)) != nil else { return }
            try? file.write(contentsOf: withUnsafeBytes(of: size.littleEndian) { Data($0) })
        }
        guard let size = try? file.seekToEnd(), let head = read(0, 12), head.prefix(4) == Data("RIFF".utf8),
              head.suffix(4) == Data("WAVE".utf8) else { return }
        var offset: UInt64 = 12
        while let chunk = read(offset, 8) {
            let length = chunk.suffix(4).reversed().reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
            let body = offset + 8
            if chunk.prefix(4) == Data("data".utf8) {
                guard length == 0 || body + length > size else { return }
                write(size - body, at: offset + 4)
                write(size - 8, at: 4)
                return
            }
            offset = body + length + length % 2
        }
    }

    static func permissionState() -> MicrophonePermissionState {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: return .authorized
        case .notDetermined: return .notDetermined
        case .denied, .restricted: return .denied
        @unknown default: return .denied
        }
    }

    static func requestPermission() async -> Bool {
        await withCheckedContinuation { continuation in
            AVCaptureDevice.requestAccess(for: .audio) { granted in
                continuation.resume(returning: granted)
            }
        }
    }

    /// `isPrivate` marks the file, so a crash cannot turn it into a recording that is offered again.
    func start(isPrivate: Bool = false) async throws {
        try Task.checkCancellation()
        if isRecording { return }

        let state = Self.permissionState()
        if state == .notDetermined {
            let granted = await Self.requestPermission()
            guard granted else { throw RecorderError.permissionDenied }
        } else if state == .denied {
            throw RecorderError.permissionDenied
        }

        try Task.checkCancellation()
        guard !isRecording else { return }
        let tempDir = Self.folder
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let url = tempDir.appendingPathComponent("\(isPrivate ? "private" : "rec")-\(UUID().uuidString).wav")

        let settings: [String: Any] = [
            AVFormatIDKey: Int(kAudioFormatLinearPCM),
            AVSampleRateKey: 16_000.0,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false
        ]

        defer { if currentURL != url { try? FileManager.default.removeItem(at: url) } }
        let rec = try AVAudioRecorder(url: url, settings: settings)
        rec.isMeteringEnabled = true
        guard rec.prepareToRecord(), rec.record() else {
            throw RecorderError.failedToStart
        }

        self.recorder = rec
        self.currentURL = url
        self.startedAt = Date()
        self.elapsedSeconds = 0
        self.levels = Array(repeating: 0.14, count: 24)
        self.stalledSamples = 0
        self.isRecording = true

        meterTimer?.invalidate()
        let timer = Timer(timeInterval: 1.0 / 24.0, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.sampleMeter()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        meterTimer = timer
    }

    func stop() -> (url: URL, durationMs: Int)? {
        guard isRecording else { return nil }
        meterTimer?.invalidate()
        meterTimer = nil

        let duration = Date().timeIntervalSince(startedAt ?? Date())
        recorder?.stop()
        recorder = nil
        isRecording = false
        elapsedSeconds = 0
        levels = Array(repeating: 0.12, count: 24)

        guard let url = currentURL else { return nil }
        currentURL = nil
        return (url, Int(min(duration, Self.duration(of: url) ?? duration) * 1000))
    }

    func cancel() {
        if let result = stop() {
            try? FileManager.default.removeItem(at: result.url)
        }
    }

    private func sampleMeter() {
        guard let rec = recorder else { return }
        guard rec.isRecording else {
            stalledSamples += 1
            if stalledSamples == 6 { onInterrupted?() }
            return
        }
        stalledSamples = 0
        rec.updateMeters()
        let db = rec.averagePower(forChannel: 0) // -160 ... 0
        let clamped = max(-52.0, min(-2.0, Double(db)))
        let normalized = CGFloat((clamped + 52.0) / 50.0)
        let eased = max(0.10, pow(normalized, 0.78))

        levels = levels.dropFirst() + [eased]
        if let startedAt {
            elapsedSeconds = Date().timeIntervalSince(startedAt)
        }
    }
}
