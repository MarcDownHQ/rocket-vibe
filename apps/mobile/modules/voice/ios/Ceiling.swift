/// What a media server takes of this side's shared screen: squares of 16 pixels a
/// side, pictures a second, kilobits a second; none at all of one of them is a pause.
struct Ceiling: Equatable {
  var blocks: Int?
  var rate: Int?
  var kilobits: Int?

  var paused: Bool { blocks == 0 || rate == 0 || kilobits == 0 }

  /// How much smaller each side of a picture of this size goes out.
  func scale(_ width: Int, _ height: Int) -> Double {
    guard let blocks, blocks > 0 else { return 1 }
    var step = 0
    while true {
      let scale = 1 + Double(step) * 0.05
      let side = { (pixels: Int) in (Double(pixels) / scale / 16).rounded(.up) }
      if side(width) * side(height) <= Double(blocks) { return scale }
      step += 1
    }
  }
}
