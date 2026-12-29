//! A camera keeps the dots as its sensor saw them, and writes beside them which way is up. That note is
//! not kept, so the dots are turned as it says before it is dropped.

use super::Dots;

/// The tag by which EXIF says it.
const ORIENTATION: u16 = 0x0112;

/// How the dots are to be turned, from 1 to 8 as EXIF counts. 1 is as they are, and also what is made
/// of a note that cannot be read: it says nothing about what the picture may be.
pub(super) fn orientation(exif: &[u8]) -> u8 {
    read(exif.strip_prefix(b"Exif\0\0").unwrap_or(exif)).unwrap_or(1)
}

/// EXIF is a TIFF file: which end its numbers begin at, and where its first list of tags is.
fn read(tiff: &[u8]) -> Option<u8> {
    let big = match tiff.get(..4)? {
        b"MM\0*" => true,
        b"II*\0" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let two: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if big {
            u16::from_be_bytes(two)
        } else {
            u16::from_le_bytes(two)
        })
    };
    let four: [u8; 4] = tiff.get(4..8)?.try_into().ok()?;
    let list = if big {
        u32::from_be_bytes(four)
    } else {
        u32::from_le_bytes(four)
    };
    let list = usize::try_from(list).ok()?;
    // Each is 12 bytes: the tag, the kind, how many, and the value.
    for one in 0..usize::from(short(list)?) {
        let at = list.checked_add(2)?.checked_add(one.checked_mul(12)?)?;
        if short(at)? == ORIENTATION {
            let says = u8::try_from(short(at.checked_add(8)?)?).ok()?;
            return (1..=8).contains(&says).then_some(says);
        }
    }
    None
}

/// The dots as somebody is to see them.
pub(super) fn turned(dots: Dots, orientation: u8) -> Dots {
    if !(2..=8).contains(&orientation) {
        return dots;
    }
    let (width, height) = (dots.width as usize, dots.height as usize);
    let (right, bottom) = (width.saturating_sub(1), height.saturating_sub(1));
    let each = dots.channels.samples();
    // From 5 on a side becomes the top.
    let (new_width, new_height) = if orientation >= 5 {
        (dots.height, dots.width)
    } else {
        (dots.width, dots.height)
    };
    let mut bytes = Vec::with_capacity(dots.bytes.len());
    for y in 0..new_height as usize {
        for x in 0..new_width as usize {
            // Which dot of what was sent stands here.
            let (from_x, from_y) = match orientation {
                2 => (right.saturating_sub(x), y),
                3 => (right.saturating_sub(x), bottom.saturating_sub(y)),
                4 => (x, bottom.saturating_sub(y)),
                5 => (y, x),
                6 => (y, bottom.saturating_sub(x)),
                7 => (right.saturating_sub(y), bottom.saturating_sub(x)),
                _ => (right.saturating_sub(y), x),
            };
            let at = (from_y * width + from_x) * each;
            // Dots that are too few are found when they are written.
            bytes.extend_from_slice(dots.bytes.get(at..at + each).unwrap_or_default());
        }
    }
    Dots {
        width: new_width,
        height: new_height,
        channels: dots.channels,
        bytes,
    }
}
