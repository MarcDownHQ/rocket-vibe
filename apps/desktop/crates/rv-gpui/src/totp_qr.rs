//! The QR code of an authenticator setup link, drawn black on white whatever the theme.

use gpui_kit::*;
use qrcode::{Color as Module, EcLevel, QrCode};

const QUIET_ZONE: usize = 4;
const MODULE_PIXELS: usize = 4;

struct Matrix {
    width: usize,
    dark: Vec<bool>,
}

impl Matrix {
    fn totp(uri: &str) -> Option<Self> {
        if !uri.starts_with("otpauth://totp/") {
            return None;
        }
        let code = QrCode::with_error_correction_level(uri.as_bytes(), EcLevel::M).ok()?;
        let inner = code.width();
        let width = inner + 2 * QUIET_ZONE;
        let mut dark = vec![false; width * width];
        for (index, color) in code.to_colors().into_iter().enumerate() {
            let (x, y) = (index % inner, index / inner);
            dark[(y + QUIET_ZONE) * width + x + QUIET_ZONE] = color == Module::Dark;
        }
        Some(Self { width, dark })
    }

    fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.width + x]
    }

    /// The dark stretches of each line: its row, where it starts, how long it is.
    fn runs(&self) -> Vec<(usize, usize, usize)> {
        let mut runs = Vec::new();
        for y in 0..self.width {
            let mut x = 0;
            while x < self.width {
                let long = (x..self.width).take_while(|x| self.dark(*x, y)).count();
                if long > 0 {
                    runs.push((y, x, long));
                }
                x += long + 1;
            }
        }
        runs
    }
}

/// The code of a setup link, None when it is not one. `label` names it to a
/// screen reader.
pub fn qr(uri: &str, label: impl Into<SharedString>) -> Option<impl IntoElement> {
    let matrix = Matrix::totp(uri)?;
    let (width, runs) = (matrix.width, matrix.runs());
    let side = px((width * MODULE_PIXELS) as f32);
    let drawing = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            window.paint_quad(fill(bounds, white()));
            // Whole device pixels: a blurred edge is harder to scan.
            let scale = window.scale_factor();
            let module = ((MODULE_PIXELS as f32 * scale).floor() / scale).max(1. / scale);
            let snap = |at: Pixels| (f32::from(at) * scale).round() / scale;
            let slack = (f32::from(bounds.size.width) - module * width as f32) / 2.;
            let (left, top) = (snap(bounds.origin.x + px(slack)), snap(bounds.origin.y + px(slack)));
            for (y, x, long) in runs {
                let corner = point(px(left + x as f32 * module), px(top + y as f32 * module));
                window.paint_quad(fill(Bounds::new(corner, size(px(long as f32 * module), px(module))), black()));
            }
        },
    )
    .size(side);
    Some(div().id("totp-qr").role(Role::Image).aria_label(label.into()).flex_none().size(side).child(drawing))
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    const URI: &str = "otpauth://totp/RocketVibe-0a1b2c3d:ada?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP&issuer=RocketVibe-0a1b2c3d&algorithm=SHA1&digits=6&period=30";

    #[test]
    fn a_setup_link_encodes_to_a_version_8_symbol_with_a_quiet_zone() {
        let matrix = Matrix::totp(URI).unwrap();
        assert_eq!(matrix.width, 17 + 4 * 8 + 2 * QUIET_ZONE);
        for i in 0..QUIET_ZONE {
            for j in 0..matrix.width {
                for (x, y) in [(i, j), (j, i), (matrix.width - 1 - i, j), (j, matrix.width - 1 - i)] {
                    assert!(!matrix.dark(x, y));
                }
            }
        }
        let finder: Vec<String> = (0..7)
            .map(|y| (0..7).map(|x| if matrix.dark(x + QUIET_ZONE, y + QUIET_ZONE) { "1" } else { "0" }).collect())
            .collect();
        assert_eq!(finder, ["1111111", "1000001", "1011101", "1011101", "1011101", "1000001", "1111111"]);
    }

    #[test]
    fn only_otpauth_totp_links_are_drawn() {
        assert!(Matrix::totp("https://example.com/").is_none());
        assert!(Matrix::totp("otpauth://hotp/x?secret=A").is_none());
    }

    #[test]
    fn the_runs_cover_every_dark_module_and_no_other() {
        let matrix = Matrix::totp(URI).unwrap();
        let mut drawn = vec![false; matrix.width * matrix.width];
        for (y, x, long) in matrix.runs() {
            for at in x..x + long {
                assert!(!std::mem::replace(&mut drawn[y * matrix.width + at], true));
            }
        }
        assert_eq!(drawn, matrix.dark);
    }
}
