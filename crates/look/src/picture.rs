//! A picture that somebody sends, made harmless: it is read within limits as PNG, JPEG or WebP, its dots
//! are drawn anew as a PNG, and nothing else of what was sent is kept. No text, no place a photo was
//! taken, no colour profile, nothing behind its end, and no colour in a dot that lets all through. What
//! is shown to strangers was written here.
//!
//! The kind is told from how a file begins, never from its name or from what the sender says it is. SVG is
//! not read at all: it is a page that can carry code.
//!
//! What would be too much to keep once it is drawn anew, as a photo is, is made smaller: it is shown small.
//!
//! The limits hold before anything is unpacked: the bytes first, then the sides as the file states them,
//! and only then is room made for the dots. A decoder that would take the file at its word at a second
//! place (WebP does, see [`webp_frames`]) is checked there first. One picture is read at a time, so what
//! the worst file costs is not multiplied by how many are sent at once.

use std::io::Cursor;
use std::sync::{Mutex, PoisonError};

pub use screen::Screen;
use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// The most bytes that are taken.
pub const MOST_BYTES: usize = 512 * 1024;

/// The most bytes of a WebP picture, which are fewer. Its decoder makes room for every table that a
/// lossless stream states before it finds that the stream is short, and a made-up file gets some 650
/// times its own size: 335 MB for 512 KB, 85 MB for 128 KB (measured on 2026-12-27, `image-webp` 0.2.5).
pub const MOST_WEBP_BYTES: usize = 128 * 1024;

/// The most dots that a picture is wide or high.
pub const MOST_SIDE: u32 = 1024;

/// The most bytes that a picture drawn anew may be: it is loaded by everybody who opens a sign-in page.
pub const MOST_KEPT: usize = 200 * 1024;

/// The most room that a page gives a picture, in pixels (`.look-picture` in `pages.css`).
const SHOWN_WIDTH: u32 = 240;
const SHOWN_HEIGHT: u32 = 72;

/// How many times as large as it is shown a picture is made that would be too much to keep: twice, for the
/// screens that have two dots for a pixel. Only noise takes too much even so, and once always fits.
const MADE_SMALLER: [u32; 2] = [2, 1];
const _: () = assert!((SHOWN_WIDTH * SHOWN_HEIGHT * 4) as usize * 2 < MOST_KEPT);

/// What the PNG decoder may hold besides the dots.
const PNG_ROOM: usize = 4 * 1024 * 1024;

/// Held while a picture is read. It guards nothing that a panic could leave half done.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A picture that was drawn anew.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    png: Vec<u8>,
    seen_on_light: bool,
    seen_on_dark: bool,
}

impl Picture {
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The PNG, which holds the dots and nothing else.
    #[must_use]
    pub fn png(&self) -> &[u8] {
        &self.png
    }

    /// Whether it can be told from the page that it stands on. A black logo cannot, on a dark screen.
    #[must_use]
    pub fn is_seen_on(&self, screen: Screen) -> bool {
        match screen {
            Screen::Light => self.seen_on_light,
            Screen::Dark => self.seen_on_dark,
        }
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} by {})", self.width, self.height)
    }
}

/// Why a picture is not taken (R47).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("The picture is more than 512 KB. Save it smaller and send it again.")]
    TooManyBytes,
    #[error("A WebP picture is taken up to 128 KB. Save it as PNG and send that.")]
    TooManyWebpBytes,
    #[error(
        "This is not a PNG, JPEG or WebP picture. An SVG is not taken, since it can carry code. Save it \
         as PNG and send that."
    )]
    OtherKind,
    #[error("The picture moves. Send a still one.")]
    Animated,
    #[error(
        "The picture is more than 1024 pixels wide or high. Make it smaller and send it again."
    )]
    TooWide,
    #[error("The picture could not be read to its end. Save it again and send that.")]
    Broken,
}

impl Refused {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::TooManyBytes => "picture_too_large",
            Self::TooManyWebpBytes => "picture_too_large_for_webp",
            Self::OtherKind => "picture_of_another_kind",
            Self::Animated => "picture_moves",
            Self::TooWide => "picture_too_wide",
            Self::Broken => "picture_broken",
        }
    }
}

/// The dots of a picture, row by row, a byte for each channel.
struct Dots {
    width: u32,
    height: u32,
    channels: png::ColorType,
    bytes: Vec<u8>,
}

/// Reads what was sent and draws it anew. It can take a moment and waits for its turn, so an async caller
/// puts it on a thread that may block.
///
/// # Errors
///
/// When it is not a still PNG, JPEG or WebP picture within the limits, or does not read to its end.
pub fn clean(sent: &[u8]) -> Result<Picture, Refused> {
    if sent.len() > MOST_BYTES {
        return Err(Refused::TooManyBytes);
    }
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let dots = if sent.starts_with(b"\x89PNG\r\n\x1a\n") {
        read_png(sent)?
    } else if sent.starts_with(&[0xff, 0xd8, 0xff]) {
        read_jpeg(sent)?
    } else if sent.starts_with(b"RIFF") && sent.get(8..12) == Some(b"WEBP") {
        read_webp(sent)?
    } else {
        return Err(Refused::OtherKind);
    };
    write(dots)
}

fn sides(width: u32, height: u32) -> Result<(), Refused> {
    if width == 0 || height == 0 {
        return Err(Refused::Broken);
    }
    if width > MOST_SIDE || height > MOST_SIDE {
        return Err(Refused::TooWide);
    }
    Ok(())
}

fn read_png(sent: &[u8]) -> Result<Dots, Refused> {
    let broken = |_: png::DecodingError| Refused::Broken;
    let limits = png::Limits { bytes: PNG_ROOM };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(sent), limits);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    // A palette and fewer than 8 bits are spread out, and 16 bits are cut to 8.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let header = decoder.read_header_info().map_err(broken)?;
    sides(header.width, header.height)?;

    let mut reader = decoder.read_info().map_err(broken)?;
    if reader.info().animation_control.is_some() {
        return Err(Refused::Animated);
    }
    let mut bytes = vec![0; reader.output_buffer_size().ok_or(Refused::Broken)?];
    let frame = reader.next_frame(&mut bytes).map_err(broken)?;
    // To the end, so that a file that was cut off behind its dots is found.
    reader.finish().map_err(broken)?;
    // The note can stand after the dots, so it is read at the end.
    let note = reader.info().exif_metadata.as_deref();
    let turn = note.map_or(1, turn::orientation);
    let dots = Dots {
        width: frame.width,
        height: frame.height,
        channels: frame.color_type,
        bytes,
    };
    Ok(turn::turned(dots, turn))
}

fn read_jpeg(sent: &[u8]) -> Result<Dots, Refused> {
    let broken = |_: zune_jpeg::errors::DecodeErrors| Refused::Broken;
    // Strict: a file that is cut off or garbled is refused, and not filled in with grey.
    // The decoder's own limit on the sides is raised out of the way, so that [`sides`] is what says so.
    let options = DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(usize::from(u16::MAX))
        .set_max_height(usize::from(u16::MAX));
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(sent), options);
    decoder.decode_headers().map_err(broken)?;
    let info = decoder.info().ok_or(Refused::Broken)?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    sides(width, height)?;

    let (channels, space) = if decoder.input_colorspace() == Some(ColorSpace::Luma) {
        (png::ColorType::Grayscale, ColorSpace::Luma)
    } else {
        (png::ColorType::Rgb, ColorSpace::RGB)
    };
    decoder.set_options(options.jpeg_set_out_colorspace(space));
    let bytes = decoder.decode().map_err(broken)?;
    let turn = decoder.exif().map_or(1, |note| turn::orientation(note));
    let dots = Dots {
        width,
        height,
        channels,
        bytes,
    };
    Ok(turn::turned(dots, turn))
}

/// The WebP decoder unpacks a lossy frame at the size that the frame states, and only afterwards compares
/// that with the size of the picture: a file of 100 bytes could so claim 268 million dots. So every frame
/// is held against the limit here, before the decoder sees the file, and an animation is turned away.
fn webp_frames(sent: &[u8]) -> Result<(), Refused> {
    let mut rest = sent.get(12..).ok_or(Refused::Broken)?;
    while let Some((head, after)) = rest.split_at_checked(8) {
        let (name, length) = head.split_at_checked(4).ok_or(Refused::Broken)?;
        let length = <[u8; 4]>::try_from(length).map_err(|_| Refused::Broken)?;
        let length = usize::try_from(u32::from_le_bytes(length)).map_err(|_| Refused::Broken)?;
        let byte = |at: usize| after.get(at).copied().map(u32::from).ok_or(Refused::Broken);
        match name {
            b"ANIM" | b"ANMF" => return Err(Refused::Animated),
            // After 3 bytes of tag and 3 that begin a frame: 14 bits of width and 14 of height.
            b"VP8 " => sides(
                (byte(6)? | byte(7)? << 8) & 0x3fff,
                (byte(8)? | byte(9)? << 8) & 0x3fff,
            )?,
            // After one byte that begins it: the width less one in 14 bits, then the height so.
            b"VP8L" => {
                let both = byte(1)? | byte(2)? << 8 | byte(3)? << 16 | byte(4)? << 24;
                sides((both & 0x3fff) + 1, ((both >> 14) & 0x3fff) + 1)?;
            }
            _ => {}
        }
        // A chunk of odd length has a byte of padding.
        rest = after
            .get(length.saturating_add(length % 2)..)
            .unwrap_or_default();
    }
    Ok(())
}

fn read_webp(sent: &[u8]) -> Result<Dots, Refused> {
    let broken = |_: image_webp::DecodingError| Refused::Broken;
    if sent.len() > MOST_WEBP_BYTES {
        return Err(Refused::TooManyWebpBytes);
    }
    webp_frames(sent)?;
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(sent)).map_err(broken)?;
    let (width, height) = decoder.dimensions();
    sides(width, height)?;
    if decoder.is_animated() {
        return Err(Refused::Animated);
    }
    let channels = if decoder.has_alpha() {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    };
    let mut bytes = vec![0; decoder.output_buffer_size().ok_or(Refused::Broken)?];
    decoder.read_image(&mut bytes).map_err(broken)?;
    // A note that cannot be read is no reason to refuse the picture.
    let note = decoder.exif_metadata().ok().flatten();
    let turn = note.map_or(1, |note| turn::orientation(&note));
    let dots = Dots {
        width,
        height,
        channels,
        bytes,
    };
    Ok(turn::turned(dots, turn))
}

/// Takes the colour from every dot that lets all through. Nobody sees it, and an editor often leaves there
/// what was rubbed out, which whoever fetches the picture could read.
fn forget_the_unseen(channels: png::ColorType, bytes: &mut [u8]) {
    let each = match channels {
        png::ColorType::Rgba => 4,
        png::ColorType::GrayscaleAlpha => 2,
        // No channel says how much a dot lets through.
        png::ColorType::Rgb | png::ColorType::Grayscale | png::ColorType::Indexed => return,
    };
    for dot in bytes.chunks_exact_mut(each) {
        if dot.last() == Some(&0) {
            dot.fill(0);
        }
    }
}

/// Draws the dots, smaller where they take more than is kept.
fn write(mut dots: Dots) -> Result<Picture, Refused> {
    let mut png = drawn(&mut dots)?;
    for times in MADE_SMALLER {
        if png.len() <= MOST_KEPT {
            break;
        }
        // Never held beside the next.
        drop(png);
        dots = smaller::smaller(dots, SHOWN_WIDTH * times, SHOWN_HEIGHT * times);
        png = drawn(&mut dots)?;
    }
    Ok(Picture {
        seen_on_light: screen::is_seen(&dots, Screen::Light),
        seen_on_dark: screen::is_seen(&dots, Screen::Dark),
        width: dots.width,
        height: dots.height,
        png,
    })
}

fn drawn(dots: &mut Dots) -> Result<Vec<u8>, Refused> {
    forget_the_unseen(dots.channels, &mut dots.bytes);
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, dots.width, dots.height);
    encoder.set_color(dots.channels);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|_| Refused::Broken)?;
    // Fails when the dots are not as many as the sides say.
    writer
        .write_image_data(&dots.bytes)
        .map_err(|_| Refused::Broken)?;
    writer.finish().map_err(|_| Refused::Broken)?;
    Ok(png)
}

mod screen;
mod smaller;
#[cfg(test)]
mod tests;
mod turn;
