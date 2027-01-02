//! Whether a picture can be seen at all where it is shown. A black logo is not, on a dark screen.

use super::Dots;
use crate::colour::to_linear;

/// The ground that a picture stands on, as whoever opens the page has set their device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Light,
    Dark,
}

impl Screen {
    /// `--ground` of `tokens.css`, which a test holds this against.
    pub(super) fn ground(self) -> [u8; 3] {
        match self {
            Self::Light => LIGHT,
            Self::Dark => DARK,
        }
    }
}

const LIGHT: [u8; 3] = [0xdc, 0xea, 0xe3];
const DARK: [u8; 3] = [0x08, 0x16, 0x11];

/// A dot with less than this against the ground is not told from it. Text needs 4.5 to be read.
const TOLD_APART: f64 = 1.5;

/// So much of what lets itself be seen has to stand out, in parts of a hundred. It is little, since thin
/// writing on a wide ground of its own is.
const ENOUGH: u64 = 2;

pub(super) fn is_seen(dots: &Dots, screen: Screen) -> bool {
    let linear: [f64; 256] = std::array::from_fn(|one| to_linear(one as f64 / 255.0));
    let light = |[r, g, b]: [u8; 3]| {
        let of = |one: u8| linear.get(usize::from(one)).copied().unwrap_or_default();
        0.2126 * of(r) + 0.7152 * of(g) + 0.0722 * of(b)
    };
    let ground = screen.ground();
    let behind = light(ground);
    // The contrast of WCAG.
    let contrast = |one: f64| (one.max(behind) + 0.05) / (one.min(behind) + 0.05);
    let (mut all, mut apart) = (0_u64, 0_u64);
    for dot in dots.bytes.chunks_exact(dots.channels.samples()) {
        let (colour, alpha) = match *dot {
            [grey] => ([grey; 3], u8::MAX),
            [grey, alpha] => ([grey; 3], alpha),
            [r, g, b] => ([r, g, b], u8::MAX),
            [r, g, b, alpha] => ([r, g, b], alpha),
            _ => continue,
        };
        let alpha = u16::from(alpha);
        let mixed = |one: u8, under: u8| {
            let sum = u16::from(one) * alpha + u16::from(under) * (255 - alpha);
            u8::try_from(sum / 255).unwrap_or(u8::MAX)
        };
        let [r, g, b] = colour;
        let [under_r, under_g, under_b] = ground;
        let shown = [mixed(r, under_r), mixed(g, under_g), mixed(b, under_b)];
        all += u64::from(alpha);
        if contrast(light(shown)) >= TOLD_APART {
            apart += u64::from(alpha);
        }
    }
    apart > 0 && apart * 100 >= all * ENOUGH
}
