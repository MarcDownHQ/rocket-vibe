#if canImport(CoreGraphics)
import CoreGraphics
#else
import Foundation
#endif

public struct ImageZoom: Equatable {
    public static let maximum: CGFloat = 12
    public private(set) var scale: CGFloat = 1
    public private(set) var offset = CGSize.zero

    public init() {}

    public func scaled(by factor: CGFloat, around anchor: CGSize = .zero) -> Self {
        var next = self
        next.scale = min(max(scale * factor, 1), Self.maximum)
        if next.scale == 1 { return Self() }
        let ratio = next.scale / scale
        next.offset = CGSize(
            width: anchor.width + (offset.width - anchor.width) * ratio,
            height: anchor.height + (offset.height - anchor.height) * ratio)
        return next
    }

    public func panned(by delta: CGSize, fitted: CGSize, viewport: CGSize) -> Self {
        func clamp(_ value: CGFloat, _ movement: CGFloat, image: CGFloat, window: CGFloat) -> CGFloat {
            let limit = max(0, (image * scale - window) / 2)
            let start = min(max(value, -limit), limit)
            return min(max(start + movement, -limit), limit)
        }
        var next = self
        next.offset = CGSize(
            width: clamp(offset.width, delta.width, image: fitted.width, window: viewport.width),
            height: clamp(offset.height, delta.height, image: fitted.height, window: viewport.height))
        return next
    }
}
