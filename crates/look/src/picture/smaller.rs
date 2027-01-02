//! A photo has few bytes as a JPEG and many as a PNG, which is all that is kept. It is shown small, so one
//! that would be too much is made smaller here, and nobody sees it.

use super::Dots;

/// The dots, no more of them than fit into these sides, and as wide for their height as they were. Each new
/// one is the mean of those that it stands for, by how much of each it covers and how much that lets
/// through: so what cannot be seen has no part in it.
pub(super) fn smaller(dots: Dots, most_width: u32, most_height: u32) -> Dots {
    let (width, height) = fitting(dots.width, dots.height, most_width, most_height);
    if (width, height) == (dots.width, dots.height) {
        return dots;
    }
    let (old_width, old_height) = (dots.width as usize, dots.height as usize);
    let each = dots.channels.samples();
    let lets_through = matches!(
        dots.channels,
        png::ColorType::Rgba | png::ColorType::GrayscaleAlpha
    );
    let colours = each - usize::from(lets_through);
    let mut bytes = Vec::with_capacity(width as usize * height as usize * each);
    for y in 0..height as usize {
        for x in 0..width as usize {
            // At most 1024 by 1024 dots, times 255, times 255: far from the end of 64 bits.
            let (mut sums, mut covered, mut seen) = ([0_u64; 3], 0_u64, 0_u64);
            for (row, high) in covers(y, old_height, height as usize) {
                for (column, wide) in covers(x, old_width, width as usize) {
                    let at = (row * old_width + column) * each;
                    let dot = dots.bytes.get(at..at + each).unwrap_or_default();
                    let (colour, alpha) = dot.split_at_checked(colours).unwrap_or_default();
                    let share = high * wide;
                    let weight = share * alpha.first().map_or(255, |one| u64::from(*one));
                    covered += share;
                    seen += weight;
                    for (sum, one) in sums.iter_mut().zip(colour) {
                        *sum += weight * u64::from(*one);
                    }
                }
            }
            bytes.extend(sums.iter().take(colours).map(|sum| mean(*sum, seen)));
            if lets_through {
                bytes.push(mean(seen, covered));
            }
        }
    }
    Dots {
        width,
        height,
        channels: dots.channels,
        bytes,
    }
}

fn fitting(width: u32, height: u32, most_width: u32, most_height: u32) -> (u32, u32) {
    if width <= most_width && height <= most_height {
        return (width, height);
    }
    // Each is at most 1024, so no product is too large.
    let scaled = |side: u32, most: u32, of: u32| ((side * most + of / 2) / of).max(1);
    if width * most_height > most_width * height {
        (most_width, scaled(height, most_width, width))
    } else {
        (scaled(width, most_height, height), most_height)
    }
}

/// Which of `old` dots in a row the new one at `at` covers, when `new` of them take their place, and how
/// much of each. A whole old dot counts as `new`.
fn covers(at: usize, old: usize, new: usize) -> impl Iterator<Item = (usize, u64)> {
    let (begins, ends) = (at * old, (at + 1) * old);
    (begins / new..ends.div_ceil(new)).map(move |one| {
        let much = ends.min((one + 1) * new) - begins.max(one * new);
        (one, much as u64)
    })
}

fn mean(sum: u64, of: u64) -> u8 {
    let mean = (sum + of / 2).checked_div(of).unwrap_or_default();
    u8::try_from(mean).unwrap_or(u8::MAX)
}
