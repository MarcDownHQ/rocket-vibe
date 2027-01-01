//! What a media server takes of this side's shared screen.

/// Squares of 16 pixels a side, pictures a second, kilobits a second; none at
/// all of one of them is a pause.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ceiling {
    pub blocks: Option<u32>,
    pub rate: Option<u32>,
    pub bits: Option<u32>,
}

impl Ceiling {
    pub fn paused(self) -> bool {
        [self.blocks, self.rate, self.bits].contains(&Some(0))
    }

    /// How much smaller each side of a `width` by `height` picture goes out.
    pub fn scale(self, width: u32, height: u32) -> f64 {
        let Some(blocks) = self.blocks.filter(|blocks| *blocks > 0) else { return 1.0 };
        let fits = |scale: f64| {
            let side = |pixels: u32| (f64::from(pixels) / scale / 16.0).ceil();
            side(width) * side(height) <= f64::from(blocks)
        };
        (0..).map(|step| 1.0 + f64::from(step) * 0.05).find(|scale| fits(*scale)).unwrap_or(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(blocks: u32, width: u32, height: u32) -> f64 {
        Ceiling { blocks: Some(blocks), ..Ceiling::default() }.scale(width, height)
    }

    #[test]
    fn a_screen_goes_out_as_large_as_the_ceiling_takes_and_no_larger() {
        assert_eq!(Ceiling::default().scale(1920, 1080), 1.0);
        assert_eq!(scale(8160, 1920, 1080), 1.0);
        assert!((scale(3600, 1920, 1080) - 1.5).abs() < 0.051);
        assert_eq!(scale(3600, 640, 360), 1.0, "never larger than it is");
        for (blocks, width, height) in [(920, 1920, 1080), (396, 1080, 2400), (1, 3840, 1080)] {
            let scale = scale(blocks, width, height);
            let side = |pixels: u32| (f64::from(pixels) / scale / 16.0).ceil() as u32;
            assert!(side(width) * side(height) <= blocks, "{blocks} {width}x{height} {scale}");
        }
    }

    #[test]
    fn nothing_taken_is_a_pause() {
        assert!(Ceiling { blocks: Some(0), ..Ceiling::default() }.paused());
        assert!(Ceiling { rate: Some(0), ..Ceiling::default() }.paused());
        assert!(!Ceiling::default().paused());
        assert_eq!(scale(0, 1920, 1080), 1.0);
    }
}
