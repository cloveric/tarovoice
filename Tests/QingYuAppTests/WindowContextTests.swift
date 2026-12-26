import XCTest
@testable import QingYuApp
import QingYuCore

final class WindowContextTests: XCTestCase {
    @MainActor
    func testKeyUpConsumesOnlyTheReadyPartAndDiscardsLateResults() async {
        let current = WindowContextCapture()
        let near = SpellingContext(entries: [.init(term: "林辰宇")], preceding: "林辰宇")
        let late = SpellingContext(entries: [.init(term: "林晨雨")], preceding: "林晨雨")
        let started = expectation(description: "Partial snapshot published")
        let next = expectation(description: "Next recording has a different mailbox")
        let gate = DispatchSemaphore(value: 0)
        current.start { active, publish in
            publish(near)
            started.fulfill()
            // The worker cannot finish until *after* take() returns.
            XCTAssertEqual(gate.wait(timeout: .now() + 5), .success)
            XCTAssertFalse(active())
            publish(late)
        }
        await fulfillment(of: [started], timeout: 5)
        XCTAssertEqual(current.take(), near)
        XCTAssertTrue(current.take().isEmpty)
        current.start { active, _ in
            XCTAssertTrue(active())
            next.fulfill()
        }
        gate.signal()
        await fulfillment(of: [next], timeout: 5)
        XCTAssertTrue(current.take().isEmpty)
    }

    @MainActor
    func testCancellationDiscardsPendingAndReadyMatches() async {
        let current = WindowContextCapture()
        let ready = expectation(description: "Ready for cancellation")
        let context = SpellingContext(entries: [.init(term: "林辰宇")], preceding: "林辰宇")
        current.start { _, publish in
            publish(context)
            ready.fulfill()
        }
        await fulfillment(of: [ready], timeout: 5)
        current.cancel()
        XCTAssertTrue(current.take().isEmpty)
        let started = expectation(description: "Reading")
        let ended = expectation(description: "Late read ignored")
        let gate = DispatchSemaphore(value: 0)
        current.start { _, publish in
            started.fulfill()
            XCTAssertEqual(gate.wait(timeout: .now() + 5), .success)
            publish(context)
            ended.fulfill()
        }
        await fulfillment(of: [started], timeout: 5)
        XCTAssertTrue(current.take().isEmpty)
        gate.signal()
        await fulfillment(of: [ended], timeout: 5)
        XCTAssertTrue(current.take().isEmpty)
    }
}
