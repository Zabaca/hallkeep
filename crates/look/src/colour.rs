//! From one colour, the colour and the text that goes on it, by the same sums as `accentFor` in the console
//! (`console/src/theme/accent.ts`). The console shows them before they are saved and the server draws the
//! sign-in page with them, so the two have to agree to the last digit: `cases/accent.json` is read by the
//! tests of both.
//!
//! Every pair of a colour and what goes on it reads at WCAG AA, whatever the colour: of black and white one
//! always reads on it, the worse of the two still above 4.5. So no colour has to be moved.

use std::fmt;

/// Red, green and blue, each from 0 to 1.
type Rgb = [f64; 3];

/// WCAG AA for text of any size.
const READABLE: f64 = 4.5;

/// Longer than any way of writing a colour. What is longer is not read at all.
const LONGEST: usize = 100;

const BLACK: Rgb = [0.0, 0.0, 0.0];
const WHITE: Rgb = [1.0, 1.0, 1.0];

/// A colour as a page is told it, written `#rrggbb`. Only the sums here make one, so it is safe to put into
/// a stylesheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour([u8; 3]);

impl fmt::Display for Colour {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

/// The custom properties of `tokens.css` that belong to the accent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shades {
    /// `--accent`
    pub accent: Colour,
    /// `--accent-hover`
    pub accent_hover: Colour,
    /// `--on-accent`
    pub on_accent: Colour,
    /// `--on-accent-soft`
    pub on_accent_soft: Colour,
    /// `--in-accent`
    pub in_accent: Colour,
}

/// Why a colour is not taken. The console has the same two, with the same codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("This is not read as a colour. Write it like #1a7f64.")]
    NotRead,
    #[error(
        "A colour that lets what is behind it show is not taken. Leave out how see-through it is."
    )]
    SeeThrough,
}

impl Refused {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::NotRead => "colour_not_read",
            Self::SeeThrough => "colour_see_through",
        }
    }
}

/// The shades of a colour. It takes `#rgb` and `#rrggbb`, `rgb()`, `hsl()` and `oklch()`.
///
/// # Errors
///
/// When it is not one of these, or lets what is behind it show.
pub fn accent_for(colour: &str) -> Result<Shades, Refused> {
    let (rgb, alpha) = read(colour).ok_or(Refused::NotRead)?;
    if alpha < 1.0 {
        return Err(Refused::SeeThrough);
    }
    let accent = shown(rgb);

    // Ink tinted like the colour itself, and plain black or white when that is too faint.
    let hue = rgb_to_hue(accent);
    let tint = chroma_of(accent);
    let dark = shown(oklch_to_rgb(0.225, tint.min(0.055), hue));
    let light = shown(oklch_to_rgb(0.975, tint.min(0.015), hue));
    let tinted = best(accent, dark, light);
    let ink = if contrast(accent, tinted) >= READABLE {
        tinted
    } else {
        best(accent, BLACK, WHITE)
    };

    let soft = mix(ink, accent, 0.12);
    let ink_is_dark = luminance(ink) < luminance(accent);
    let towards_ink = mix(accent, ink, 0.1);
    let hover = if contrast(towards_ink, ink) >= READABLE {
        towards_ink
    } else {
        mix(accent, if ink_is_dark { WHITE } else { BLACK }, 0.1)
    };
    let on_soft = if contrast(accent, soft) >= READABLE {
        soft
    } else {
        ink
    };
    let in_accent = best(
        ink,
        if ink_is_dark { light } else { dark },
        if ink_is_dark { WHITE } else { BLACK },
    );

    Ok(Shades {
        accent: written(accent),
        accent_hover: written(hover),
        on_accent: written(ink),
        on_accent_soft: written(on_soft),
        in_accent: written(in_accent),
    })
}

pub(crate) fn to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_gamma(c: f64) -> f64 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn luminance([r, g, b]: Rgb) -> f64 {
    0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b)
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

// `clamp` keeps what is not a number as it is, which is how it is found at the end.
fn clamp(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

fn oklch_to_rgb(l: f64, c: f64, h: f64) -> Rgb {
    let rad = (h * std::f64::consts::PI) / 180.0;
    let a = c * rad.cos();
    let b = c * rad.sin();
    let lms = [
        (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powf(3.0),
        (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powf(3.0),
        (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powf(3.0),
    ];
    let mix = |x: f64, y: f64, z: f64| clamp(to_gamma(x * lms[0] + y * lms[1] + z * lms[2]));
    [
        mix(4.076_741_662_1, -3.307_711_591_3, 0.230_969_929_2),
        mix(-1.268_438_004_6, 2.609_757_401_1, -0.341_319_396_5),
        mix(-0.004_196_086_3, -0.703_418_614_7, 1.707_614_701),
    ]
}

fn rgb_to_hue([r, g, b]: Rgb) -> f64 {
    let (lr, lg, lb) = (to_linear(r), to_linear(g), to_linear(b));
    let l = (0.412_221_470_8 * lr + 0.536_332_536_3 * lg + 0.051_445_992_9 * lb).cbrt();
    let m = (0.211_903_498_2 * lr + 0.680_699_545_1 * lg + 0.107_396_956_6 * lb).cbrt();
    let s = (0.088_302_461_9 * lr + 0.281_718_837_6 * lg + 0.629_978_700_5 * lb).cbrt();
    let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
    let bb = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
    (bb.atan2(a) * 180.0) / std::f64::consts::PI
}

/// How colourful a colour is, to keep a grey's text grey.
fn chroma_of([r, g, b]: Rgb) -> f64 {
    r.max(g).max(b) - r.min(g).min(b)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Option<Rgb> {
    // `min` and `max` pass over what is not a number, so it is turned away before them.
    if h.is_nan() || s.is_nan() || l.is_nan() {
        return None;
    }
    let f = |n: f64| {
        let k = (n + h / 30.0) % 12.0;
        l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    Some([f(0.0), f(8.0), f(4.0)])
}

/// A number of a CSS colour function; a percentage is that share of `whole`.
fn component(value: &str, whole: f64) -> Option<f64> {
    let (number, percent) = if let Some(number) = value.strip_suffix('%') {
        (number, true)
    } else {
        (value.strip_suffix("deg").unwrap_or(value), false)
    };
    let digits = number.strip_prefix(['+', '-']).unwrap_or(number);
    // Digits with at most one point among or around them: no exponent, no `inf`, no `nan`.
    if !digits.bytes().any(|b| b.is_ascii_digit())
        || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return None;
    }
    let n: f64 = number.parse().ok()?;
    Some(if percent { (n / 100.0) * whole } else { n })
}

fn read_hex(hex: &str) -> Option<(Rgb, f64)> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let long: String = if hex.len() <= 4 {
        hex.chars().flat_map(|d| [d, d]).collect()
    } else {
        hex.to_owned()
    };
    if !matches!(hex.len(), 3 | 4 | 6 | 8) {
        return None;
    }
    let at = |i: usize| {
        let pair = long.get(i..i + 2)?;
        Some(f64::from(u8::from_str_radix(pair, 16).ok()?) / 255.0)
    };
    let alpha = if long.len() == 8 { at(6)? } else { 1.0 };
    Some(([at(0)?, at(2)?, at(4)?], alpha))
}

fn read_function(name: &str, inside: &str) -> Option<(Rgb, f64)> {
    let mut parts = inside
        .split(|c: char| c.is_whitespace() || c == ',' || c == '/')
        .filter(|part| !part.is_empty());
    let (x, y, z) = (parts.next()?, parts.next()?, parts.next()?);
    let a = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let alpha = match a {
        Some(a) => component(a, 1.0)?,
        None => 1.0,
    };
    let rgb = match name {
        "rgb" | "rgba" => [
            component(x, 255.0)? / 255.0,
            component(y, 255.0)? / 255.0,
            component(z, 255.0)? / 255.0,
        ],
        "hsl" | "hsla" => {
            let hue = ((component(x, 360.0)? % 360.0) + 360.0) % 360.0;
            hsl_to_rgb(
                hue,
                clamp(component(y, 100.0)? / 100.0),
                clamp(component(z, 100.0)? / 100.0),
            )?
        }
        "oklch" => oklch_to_rgb(component(x, 1.0)?, component(y, 0.4)?, component(z, 360.0)?),
        _ => return None,
    };
    if rgb.iter().any(|c| c.is_nan()) || alpha.is_nan() {
        return None;
    }
    Some((rgb.map(clamp), clamp(alpha)))
}

fn read(colour: &str) -> Option<(Rgb, f64)> {
    if colour.len() > LONGEST {
        return None;
    }
    let value = colour.trim().to_lowercase();
    if let Some(hex) = value.strip_prefix('#') {
        return read_hex(hex);
    }
    let (name, rest) = value.split_once('(')?;
    let inside = rest.strip_suffix(')')?;
    if inside.contains(['(', ')']) {
        return None;
    }
    read_function(name, inside)
}

/// A channel as a display has it, from 0 to 255.
// Of 0 to 1 times 255, rounded: always in the range of the type.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn channel(c: f64) -> u8 {
    (c * 255.0).round() as u8
}

fn written(rgb: Rgb) -> Colour {
    Colour(rgb.map(channel))
}

/// The colour as a display shows it, so that what is measured is what is seen.
fn shown(rgb: Rgb) -> Rgb {
    rgb.map(|c| f64::from(channel(c)) / 255.0)
}

fn mix([r, g, b]: Rgb, [x, y, z]: Rgb, share: f64) -> Rgb {
    shown([
        r + (x - r) * share,
        g + (y - g) * share,
        b + (z - b) * share,
    ])
}

fn best(on: Rgb, first: Rgb, second: Rgb) -> Rgb {
    if contrast(on, second) > contrast(on, first) {
        second
    } else {
        first
    }
}

#[cfg(test)]
mod tests;
