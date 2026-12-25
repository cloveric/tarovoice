import AppKit
import Combine
import SwiftUI
import XCTest
import QingYuCore
@testable import QingYuApp

final class PearlTests: XCTestCase {
    private static func light(_ hex: UInt32) -> Double {
        let part = [16, 8, 0].map { bit -> Double in
            let x = Double((hex >> UInt32(bit)) & 0xFF) / 255
            return x <= 0.04045 ? x / 12.92 : pow((x + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * part[0] + 0.7152 * part[1] + 0.0722 * part[2]
    }
    private static func contrast(_ a: UInt32, _ b: UInt32) -> Double {
        let (x, y) = (light(a), light(b))
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }

    func testWordsCanBeReadOnEveryColour() {
        for colour in PearlColour.allCases {
            XCTAssertGreaterThanOrEqual(Self.contrast(colour.words, colour.ground.0), 4.5, colour.rawValue)
            XCTAssertGreaterThanOrEqual(Self.contrast(colour.wordsDark, colour.ground.1), 4.5, "\(colour.rawValue), dark")
            for glow in colour.glow {
                XCTAssertGreaterThanOrEqual(Self.contrast(colour.onGlowIsLight ? 0xFFFFFF : 0x34313E, glow), 4.5, "\(colour.rawValue), lit key")
            }
            // By day the window is close to white.
            XCTAssertGreaterThan(Self.light(colour.ground.0), 0.95, colour.rawValue)
        }
    }

    func testTheBallAnswersTheVoiceAndComesToRest() {
        var motion = PearlMotion()
        for _ in 0..<60 { motion.step(1 / 60, loudness: 0.8) }
        XCTAssertFalse(motion.isLively, "Nobody is dictating, so the room does not matter")
        XCTAssertEqual(motion.u.level, 0)
        motion.set(.listening)
        for i in 0..<120 { motion.step(1 / 60, loudness: PearlMotion.sample(at: Double(i) / 60)) }
        XCTAssertGreaterThan(motion.u.press, 0.9)
        XCTAssertGreaterThan(motion.history.max() ?? 0, 0.3)
        XCTAssertTrue(motion.isLively)
        // It shines with the voice, also with a soft one, and fades when it is quiet.
        func glow(_ loudness: Float) -> Float {
            var motion = PearlMotion()
            motion.set(.listening)
            for _ in 0..<90 { motion.step(1 / 60, loudness: loudness) }
            return motion.u.glow
        }
        XCTAssertLessThan(glow(0), 0.2)
        XCTAssertGreaterThan(glow(0.25), glow(0) * 2)
        XCTAssertGreaterThan(glow(0.7), glow(0.25) * 1.3)
        XCTAssertLessThan(glow(1), 1.3)
        motion.set(.working)
        for _ in 0..<60 { motion.step(1 / 60, loudness: 0) }
        XCTAssertGreaterThan(motion.u.busy, 0.9)
        motion.set(.quiet)
        for _ in 0..<600 { motion.step(1 / 60, loudness: 0) }
        XCTAssertFalse(motion.isLively)
        XCTAssertLessThan(motion.u.glow, 0.004, "at rest it is the ball the settings show")
        // A long pause between two pictures must not throw it off.
        motion.set(.listening)
        for _ in 0..<40 { motion.step(0.05, loudness: 1) }
        XCTAssertTrue(motion.u.level.isFinite && motion.u.press.isFinite && motion.u.level < 1.6)
    }

    @MainActor func testTheBallIsDrawnInEveryColour() throws {
        let renderer = try XCTUnwrap(PearlRenderer.shared, "Requires Metal")
        var middles = Set<[UInt8]>()
        for colour in PearlColour.allCases {
            let look = PearlLiveView.Look(radius: 50, y: 80, reach: 1, colour: colour)
            for voice in [PearlMotion.Voice.quiet, .listening, .working] {
                let motion = PearlMotion.posed(voice)
                let image = try XCTUnwrap(renderer.still(motion, PearlLiveView.uniforms(motion, look, CGSize(width: 400, height: 190), 2), scale: 2))
                let bytes = try XCTUnwrap(image.dataProvider?.data as Data?)
                func pixel(_ x: Int, _ y: Int) -> [UInt8] { let i = y * image.bytesPerRow + x * 4; return [UInt8](bytes[i..<i + 4]) }
                XCTAssertGreaterThan(pixel(400, 160)[3], 250, "\(colour) \(voice): the middle is solid")
                XCTAssertEqual(pixel(4, 4)[3], 0, "\(colour) \(voice): the corner is empty")
                if voice == .quiet { middles.insert(pixel(400, 160)) }
            }
        }
        XCTAssertEqual(middles.count, PearlColour.allCases.count)
    }

    /// Windows follow the view model. The meter of the recorder moves 24 times a second and must not wake them all.
    @MainActor func testTheMeterDoesNotRedrawEveryWindow() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        var redraws = 0
        let watch = vm.objectWillChange.sink { redraws += 1 }
        defer { watch.cancel() }
        for _ in 0..<24 { vm.recorder.objectWillChange.send() }
        XCTAssertEqual(redraws, 0)
    }

    @MainActor func testChoosingAColourIsKept() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown(); QingYuTheme.currentPalette = .pearl; QingYuTheme.pearl = .dawn }
        XCTAssertTrue(QingYuTheme.isPearl)
        vm.settings.pearl = .sea
        vm.settings.recordingLook = .bar
        XCTAssertTrue(vm.persistSettings())
        XCTAssertEqual(QingYuTheme.pearl, .sea)
        let again = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { again.shutDown() }
        XCTAssertEqual(again.settings.palette, .pearl)
        XCTAssertEqual(again.settings.pearl, .sea)
        XCTAssertEqual(again.settings.recordingLook, .bar)
    }
}
