//! The QR code of an authenticator's setup link, black on white whatever the theme.

use gpui_kit::*;
use qrcode::{Color, EcLevel, QrCode};

const QUIET_ZONE: usize = 4;
const MODULE: f32 = 4.;

pub struct Matrix {
    width: usize,
    dark: Vec<bool>,
}

impl Matrix {
    pub fn totp(uri: &str) -> Option<Self> {
        if !uri.starts_with("otpauth://totp/") {
            return None;
        }
        let code = QrCode::with_error_correction_level(uri.as_bytes(), EcLevel::M).ok()?;
        let inner = code.width();
        let width = inner + 2 * QUIET_ZONE;
        let mut dark = vec![false; width * width];
        for (index, color) in code.to_colors().into_iter().enumerate() {
            let (x, y) = (index % inner, index / inner);
            dark[(y + QUIET_ZONE) * width + x + QUIET_ZONE] = color == Color::Dark;
        }
        Some(Matrix { width, dark })
    }

    fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.width + x]
    }

    /// The dark stretches of a line: where each starts and how long it is.
    fn runs(&self, y: usize) -> Vec<(usize, usize)> {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for x in (0..self.width).filter(|x| self.dark(*x, y)) {
            match runs.last_mut() {
                Some((start, length)) if *start + *length == x => *length += 1,
                _ => runs.push((x, 1)),
            }
        }
        runs
    }

    pub fn draw(self, label: &'static str) -> impl IntoElement {
        let side = px(MODULE * self.width as f32);
        div().id("totp-qr").role(Role::Image).aria_label(label).self_center().size(side).child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    // Every module on whole pixels of the screen, or a camera reads none.
                    let scale = window.scale_factor();
                    let snap = |length: Pixels| px((f32::from(length) * scale).floor() / scale);
                    let module = snap(px(MODULE));
                    let origin = point(snap(bounds.origin.x), snap(bounds.origin.y));
                    let whole = module * self.width as f32;
                    window.paint_quad(fill(Bounds::new(origin, size(whole, whole)), rgb(0xFFFFFF)));
                    for y in 0..self.width {
                        for (x, length) in self.runs(y) {
                            let corner = point(origin.x + module * x as f32, origin.y + module * y as f32);
                            let stretch = size(module * length as f32, module);
                            window.paint_quad(fill(Bounds::new(corner, stretch), rgb(0x000000)));
                        }
                    }
                },
            )
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    const URI: &str = "otpauth://totp/RocketVibe-0a1b2c3d:ada?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP&issuer=RocketVibe-0a1b2c3d&algorithm=SHA1&digits=6&period=30";

    #[test]
    fn a_setup_link_encodes_to_a_version_8_symbol_with_a_quiet_zone() {
        let matrix = Matrix::totp(URI).unwrap();
        assert_eq!(matrix.width, 17 + 4 * 8 + 2 * QUIET_ZONE);
        for i in 0..QUIET_ZONE {
            assert!(matrix.runs(i).is_empty() && matrix.runs(matrix.width - 1 - i).is_empty());
        }
        for y in 0..matrix.width {
            let runs = matrix.runs(y);
            assert!(runs.iter().all(|(x, length)| *x >= QUIET_ZONE && x + length <= matrix.width - QUIET_ZONE));
        }
        let finder: Vec<String> = (0..7)
            .map(|y| (0..7).map(|x| if matrix.dark(x + QUIET_ZONE, y + QUIET_ZONE) { '1' } else { '0' }).collect())
            .collect();
        assert_eq!(finder, ["1111111", "1000001", "1011101", "1011101", "1011101", "1000001", "1111111"]);
    }

    #[test]
    fn the_runs_of_a_line_cover_its_dark_modules() {
        let matrix = Matrix::totp(URI).unwrap();
        for y in 0..matrix.width {
            let covered: Vec<_> = matrix.runs(y).into_iter().flat_map(|(x, length)| x..x + length).collect();
            assert_eq!(covered, (0..matrix.width).filter(|x| matrix.dark(*x, y)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn only_otpauth_totp_links_are_drawn() {
        assert!(Matrix::totp("https://example.com/").is_none());
        assert!(Matrix::totp("otpauth://hotp/x?secret=A").is_none());
    }
}
