import AppKit
import XCTest
@testable import QingYuApp

final class HUDPositionTests: XCTestCase {
    private let screen = NSRect(x: -1440, y: 110, width: 1440, height: 860)
    private let pill = NSSize(width: 430, height: 80)

    func testDefaultAndResizeWithoutDrift() {
        let initial = HUDPosition.frame(for: pill, in: screen, position: nil)
        XCTAssertEqual(initial.maxX, screen.maxX - HUDPosition.defaultRightMargin)
        XCTAssertEqual(initial.minY, screen.minY + HUDPosition.defaultBottomMargin)
        let dropped = initial.offsetBy(dx: 380, dy: 512)
        let position = HUDPosition(frame: dropped, visible: screen, display: 12)
        for size in [NSSize(width: 160, height: 84), NSSize(width: 660, height: 600)] {
            XCTAssertTrue(screen.contains(HUDPosition.frame(for: size, in: screen, position: position)))
        }
        XCTAssertEqual(HUDPosition.frame(for: pill, in: screen, position: position), dropped)
    }

    func testOffscreenDropAndDisplayChange() {
        let smaller = NSRect(x: 40, y: -600, width: 840, height: 640)
        for dx in [CGFloat(-5000), 5000] {
            for dy in [CGFloat(-5000), 5000] {
                let frame = NSRect(x: dx, y: dy, width: pill.width, height: pill.height)
                let saved = HUDPosition(frame: frame, visible: screen, display: 5)
                let resized = HUDPosition.frame(for: pill, in: smaller, position: saved)
                XCTAssertTrue(smaller.contains(resized))
                XCTAssertEqual(dx > 0 ? resized.maxX : resized.minX, dx > 0 ? smaller.maxX : smaller.minX)
                XCTAssertEqual(dy > 0 ? resized.maxY : resized.minY, dy > 0 ? smaller.maxY : smaller.minY)
            }
        }
    }
}
