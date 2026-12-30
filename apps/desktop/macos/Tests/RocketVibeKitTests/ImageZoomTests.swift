import XCTest
#if canImport(CoreGraphics)
import CoreGraphics
#endif

@testable import RocketVibeKit

final class ImageZoomTests: XCTestCase {
    let viewport = CGSize(width: 800, height: 600)

    func testClickKeepsDetailUnderCursorAndFitRecenters() {
        XCTAssertEqual(ImageZoom().offset, CGSize.zero)
        let detail = CGSize(width: 125, height: -20)
        let zoom = ImageZoom().scaled(by: 3, around: detail)
        XCTAssertEqual(zoom.offset, CGSize(width: -250, height: 40))
        XCTAssertEqual(zoom.scaled(by: 0.1), ImageZoom())
        XCTAssertEqual(zoom.scaled(by: 10).scale, 12)
    }

    func testPanStopsAtImageEdgesAndCentersTheShortSide() {
        let tall = CGSize(width: 100, height: 600)
        let zoom = ImageZoom().scaled(by: 2)
        let dragged = zoom.panned(by: CGSize(width: 1000, height: -1000), fitted: tall, viewport: viewport)
        XCTAssertEqual(dragged.offset, CGSize(width: 0, height: -300))
        let moved = dragged.scaled(by: 0.75).panned(by: CGSize(width: 0, height: 20), fitted: tall, viewport: viewport)
        XCTAssertEqual(moved.offset, CGSize(width: 0, height: -130))
    }
}
