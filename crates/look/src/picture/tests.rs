use super::*;
use proptest::prelude::*;
use std::time::Duration;

// 16 by 12 dots, a white block on green, made with ImageMagick, `cjpeg`, `cwebp` and `webpmux`.
const PLAIN_JPEG: &[u8] = include_bytes!("../../cases/pictures/plain.jpg");
const PROGRESSIVE_JPEG: &[u8] = include_bytes!("../../cases/pictures/progressive.jpg");
const GREY_JPEG: &[u8] = include_bytes!("../../cases/pictures/grey.jpg");
const CMYK_JPEG: &[u8] = include_bytes!("../../cases/pictures/cmyk.jpg");
/// 600 by 800 with the grain of a photo, which as a PNG takes over 1 MB. Made with ImageMagick too.
const PHOTO: &[u8] = include_bytes!("../../cases/pictures/photo.jpg");
const INTERLACED_PNG: &[u8] = include_bytes!("../../cases/pictures/interlaced.png");
const LOSSY_WEBP: &[u8] = include_bytes!("../../cases/pictures/lossy.webp");
const SEE_THROUGH_WEBP: &[u8] = include_bytes!("../../cases/pictures/lossy-alpha.webp");
const MOVING_WEBP: &[u8] = include_bytes!("../../cases/pictures/moving.webp");

const GREEN: [u8; 3] = [0x1a, 0x7f, 0x64];

fn png_of(
    width: u32,
    height: u32,
    set: impl FnOnce(&mut png::Encoder<'_, &mut Vec<u8>>),
    dots: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    set(&mut encoder);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(dots).unwrap();
    writer.finish().unwrap();
    out
}

fn plain_png(width: u32, height: u32) -> Vec<u8> {
    let dots = vec![0x80; width as usize * height as usize * 4];
    png_of(width, height, |_| {}, &dots)
}

/// Dots that no compression makes smaller.
fn noise(many: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    })
    .flatten()
    .take(many)
    .collect()
}

fn lossless_webp(width: u32, height: u32, dots: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    image_webp::WebPEncoder::new(&mut out)
        .encode(dots, width, height, image_webp::ColorType::Rgba8)
        .unwrap();
    out
}

/// The names of the pieces of a PNG.
fn pieces(png: &[u8]) -> Vec<String> {
    let mut rest = png.get(8..).unwrap();
    let mut names = Vec::new();
    while rest.len() >= 12 {
        let length = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        names.push(String::from_utf8_lossy(&rest[4..8]).into_owned());
        rest = &rest[length + 12..];
    }
    assert!(rest.is_empty(), "something follows the end");
    names
}

/// The dots of a picture that was drawn anew.
fn dots(picture: &Picture) -> (png::ColorType, Vec<u8>) {
    let mut reader = png::Decoder::new(Cursor::new(picture.png()))
        .read_info()
        .unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut bytes).unwrap();
    (frame.color_type, bytes)
}

fn near(one: &[u8], other: &[u8]) -> bool {
    one.iter().zip(other).all(|(a, b)| a.abs_diff(*b) <= 6)
}

#[test]
fn each_kind_is_read_and_drawn_anew_as_png() {
    for (sent, channels) in [
        (PLAIN_JPEG, png::ColorType::Rgb),
        (PROGRESSIVE_JPEG, png::ColorType::Rgb),
        (GREY_JPEG, png::ColorType::Grayscale),
        (CMYK_JPEG, png::ColorType::Rgb),
        (INTERLACED_PNG, png::ColorType::Rgb),
        (LOSSY_WEBP, png::ColorType::Rgb),
        (SEE_THROUGH_WEBP, png::ColorType::Rgba),
    ] {
        let picture = clean(sent).unwrap();
        assert_eq!((picture.width(), picture.height()), (16, 12));
        assert_eq!(pieces(picture.png()), ["IHDR", "IDAT", "IEND"]);
        let (is, bytes) = dots(&picture);
        assert_eq!(is, channels);
        if is != png::ColorType::Grayscale {
            assert!(near(&bytes[..3], &GREEN), "{channels:?}: {:?}", &bytes[..3]);
        }
    }
}

#[test]
fn what_can_be_seen_through_stays_so_and_no_dot_that_is_seen_is_changed() {
    let mut sent: Vec<u8> = noise(7 * 5 * 4);
    for dot in sent.chunks_exact_mut(4) {
        dot[3] = dot[3].max(1);
    }
    for read in [png_of(7, 5, |_| {}, &sent), lossless_webp(7, 5, &sent)] {
        let picture = clean(&read).unwrap();
        assert_eq!(dots(&picture), (png::ColorType::Rgba, sent.clone()));
    }
}

/// A PNG of one row in any form, with a palette or a see-through colour if given.
fn row(
    channels: png::ColorType,
    width: u32,
    set: impl FnOnce(&mut png::Encoder<'_, &mut Vec<u8>>),
    bytes: &[u8],
) -> Vec<u8> {
    png_of(
        width,
        1,
        |encoder| {
            encoder.set_color(channels);
            set(encoder);
        },
        bytes,
    )
}

/// An editor that rubs something out often only makes it see-through, and the colours stay in the file.
#[test]
fn what_was_rubbed_out_is_not_in_the_picture_that_is_kept() {
    use png::ColorType::{Grayscale, GrayscaleAlpha, Indexed, Rgb, Rgba};
    // Two dots each: the first was rubbed out, the second is faint and still seen.
    let rubbed = [11, 22, 33, 0, 44, 55, 66, 1];
    let forgotten = vec![0, 0, 0, 0, 44, 55, 66, 1];
    for sent in [row(Rgba, 2, |_| {}, &rubbed), lossless_webp(2, 1, &rubbed)] {
        assert_eq!(dots(&clean(&sent).unwrap()), (Rgba, forgotten.clone()));
    }
    let grey = row(GrayscaleAlpha, 2, |_| {}, &[11, 0, 44, 1]);
    assert_eq!(
        dots(&clean(&grey).unwrap()),
        (GrayscaleAlpha, vec![0, 0, 44, 1])
    );
    // A palette in which one colour is see-through, and a file that names one colour as such.
    let palette = row(
        Indexed,
        2,
        |encoder| {
            encoder.set_palette(vec![11, 22, 33, 44, 55, 66]);
            encoder.set_trns(vec![0, 1]);
        },
        &[0, 1],
    );
    assert_eq!(dots(&clean(&palette).unwrap()), (Rgba, forgotten.clone()));
    let named = row(
        Rgb,
        2,
        |encoder| encoder.set_trns(vec![0, 11, 0, 22, 0, 33]),
        &[11, 22, 33, 44, 55, 66],
    );
    assert_eq!(
        dots(&clean(&named).unwrap()),
        (Rgba, vec![0, 0, 0, 0, 44, 55, 66, 255])
    );
    let named = row(
        Grayscale,
        2,
        |encoder| encoder.set_trns(vec![0, 11]),
        &[11, 44],
    );
    assert_eq!(
        dots(&clean(&named).unwrap()),
        (GrayscaleAlpha, vec![0, 0, 44, 255])
    );
}

#[test]
fn a_palette_and_deep_dots_are_brought_to_one_byte_for_each_channel() {
    let mut palette = Vec::new();
    let mut encoder = png::Encoder::new(&mut palette, 2, 1);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::One);
    encoder.set_palette(vec![1, 2, 3, 4, 5, 6]);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0b0100_0000]).unwrap();
    writer.finish().unwrap();
    assert_eq!(
        dots(&clean(&palette).unwrap()),
        (png::ColorType::Rgb, vec![1, 2, 3, 4, 5, 6])
    );

    let mut deep = Vec::new();
    let mut encoder = png::Encoder::new(&mut deep, 1, 1);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Sixteen);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0xab, 0xcd]).unwrap();
    writer.finish().unwrap();
    assert_eq!(
        dots(&clean(&deep).unwrap()),
        (png::ColorType::Grayscale, vec![0xab])
    );
}

/// Text, the place a photo was taken, a colour profile and whatever follows the end stay behind.
#[test]
fn nothing_but_the_dots_is_kept() {
    let hidden = "<script>alert(1)</script>";
    let mut png = png_of(
        1,
        1,
        |encoder| {
            encoder
                .add_text_chunk("Comment".to_owned(), hidden.to_owned())
                .unwrap();
            encoder
                .add_ztxt_chunk("Also".to_owned(), hidden.to_owned())
                .unwrap();
        },
        &[9, 9, 9, 9],
    );
    png.extend_from_slice(hidden.as_bytes());

    // A comment and a piece of EXIF, both right after the start of the JPEG.
    let mut jpeg = PLAIN_JPEG[..2].to_vec();
    for (marker, body) in [
        (0xfe, hidden.to_owned()),
        (0xe1, format!("Exif\0\0{hidden}")),
    ] {
        jpeg.extend_from_slice(&[0xff, marker]);
        jpeg.extend_from_slice(&u16::try_from(body.len() + 2).unwrap().to_be_bytes());
        jpeg.extend_from_slice(body.as_bytes());
    }
    jpeg.extend_from_slice(&PLAIN_JPEG[2..]);
    jpeg.extend_from_slice(hidden.as_bytes());

    let mut webp = LOSSY_WEBP.to_vec();
    webp.extend_from_slice(hidden.as_bytes());

    for sent in [png, jpeg, webp] {
        let picture = clean(&sent).unwrap();
        assert_eq!(pieces(picture.png()), ["IHDR", "IDAT", "IEND"]);
        let kept = picture.png().windows(6).any(|at| at == b"script");
        assert!(!kept);
    }
}

#[test]
fn what_is_not_one_of_the_three_kinds_is_refused_svg_too() {
    for sent in [
        &b""[..],
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>",
        b"<?xml version=\"1.0\"?><svg/>",
        b"  <!doctype html>",
        b"GIF89a\x01\x00\x01\x00",
        b"BM\x3a\x00\x00\x00",
        b"RIFF\x04\x00\x00\x00WAVE",
        // The start of a PNG, without the whole of its sign.
        b"\x89PNG\r\n",
    ] {
        assert_eq!(clean(sent), Err(Refused::OtherKind), "{sent:?}");
    }
}

#[test]
fn a_picture_that_moves_is_refused() {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 1, 1);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_animated(2, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0]).unwrap();
    writer.write_image_data(&[9]).unwrap();
    writer.finish().unwrap();
    assert_eq!(clean(&png), Err(Refused::Animated));
    assert_eq!(clean(MOVING_WEBP), Err(Refused::Animated));
}

/// A PNG that states these sides and holds nothing: the sides alone have to turn it away.
fn says_png(width: u32, height: u32) -> Vec<u8> {
    let mut png = plain_png(1, 1);
    png[16..20].copy_from_slice(&width.to_be_bytes());
    png[20..24].copy_from_slice(&height.to_be_bytes());
    let check = crc(&png[12..29]);
    png[29..33].copy_from_slice(&check.to_be_bytes());
    png
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |mut crc, &byte| {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
        crc
    })
}

fn chunk(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = name.to_vec();
    out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    out.extend_from_slice(body);
    out.resize(out.len() + body.len() % 2, 0);
    out
}

fn riff(chunks: &[Vec<u8>]) -> Vec<u8> {
    let body = chunks.concat();
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&u32::try_from(body.len() + 4).unwrap().to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(&body);
    out
}

/// The beginning of a lossy frame that states these sides.
fn vp8(width: u16, height: u16) -> Vec<u8> {
    let mut body = vec![0, 0, 0, 0x9d, 0x01, 0x2a];
    body.extend_from_slice(&width.to_le_bytes());
    body.extend_from_slice(&height.to_le_bytes());
    body.resize(64, 0);
    chunk(b"VP8 ", &body)
}

fn vp8l(width: u32, height: u32) -> Vec<u8> {
    let mut body = vec![0x2f];
    body.extend_from_slice(&((width - 1) | (height - 1) << 14).to_le_bytes());
    body.resize(64, 0);
    chunk(b"VP8L", &body)
}

/// The piece of an extended file that states the size of the picture.
fn vp8x(width: u32, height: u32) -> Vec<u8> {
    let mut body = vec![0; 4];
    body.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    body.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    chunk(b"VP8X", &body)
}

#[test]
fn a_picture_that_is_too_wide_or_high_is_refused_by_what_it_states() {
    for (width, height) in [(1025, 1), (1, 1025), (100_000, 100_000), (1 << 30, 1)] {
        assert_eq!(clean(&says_png(width, height)), Err(Refused::TooWide));
    }
    let mut jpeg = PLAIN_JPEG.to_vec();
    let frame = jpeg.windows(2).position(|at| at == [0xff, 0xc0]).unwrap();
    jpeg[frame + 5..frame + 7].copy_from_slice(&40_000_u16.to_be_bytes());
    assert_eq!(clean(&jpeg), Err(Refused::TooWide));

    assert_eq!(clean(&riff(&[vp8(16_383, 16_383)])), Err(Refused::TooWide));
    assert_eq!(clean(&riff(&[vp8l(1025, 1)])), Err(Refused::TooWide));
    // Small by what the file says of itself, and huge by what its frame says.
    for frame in [vp8(16_383, 16_383), vp8l(16_384, 16_384)] {
        let both = riff(&[vp8x(10, 10), chunk(b"abc ", b"x"), frame]);
        assert_eq!(clean(&both), Err(Refused::TooWide));
    }
    // And the other way about.
    assert_eq!(
        clean(&riff(&[vp8x(2000, 10), vp8(10, 10)])),
        Err(Refused::TooWide)
    );

    let most = clean(&plain_png(MOST_SIDE, MOST_SIDE)).unwrap();
    assert_eq!((most.width(), most.height()), (MOST_SIDE, MOST_SIDE));
}

#[test]
fn a_picture_of_too_many_bytes_is_refused_before_it_is_read() {
    let mut sent = plain_png(1, 1);
    sent.resize(MOST_BYTES, 0);
    assert!(clean(&sent).is_ok());
    sent.push(0);
    assert_eq!(clean(&sent), Err(Refused::TooManyBytes));

    // WebP is taken up to less.
    let mut sent = LOSSY_WEBP.to_vec();
    sent.resize(MOST_WEBP_BYTES, 0);
    assert!(clean(&sent).is_ok());
    sent.push(0);
    assert_eq!(clean(&sent), Err(Refused::TooManyWebpBytes));
}

fn noisy(width: u32, height: u32, channels: png::ColorType) -> Dots {
    Dots {
        width,
        height,
        channels,
        bytes: noise(width as usize * height as usize * channels.samples()),
    }
}

/// A JPEG or a palette can be a third of the bytes that its dots take, or less. What is kept is loaded by
/// everybody who opens a sign-in page: 200 KB of it at most.
#[test]
fn a_picture_that_is_too_large_to_keep_once_drawn_anew_is_made_smaller() {
    use png::ColorType::{Grayscale, GrayscaleAlpha, Rgb, Rgba};
    for (width, height, channels, becomes) in [
        // It can be kept as it is.
        (1024, 60, Rgb, (1024, 60)),
        // Twice as large as it is shown, as wide for its height as it was.
        (1024, 70, Rgb, (480, 33)),
        (600, 800, Rgb, (108, 144)),
        (1024, 1024, Grayscale, (144, 144)),
        (1024, 1024, GrayscaleAlpha, (144, 144)),
        (800, 240, Rgb, (480, 144)),
        // Noise that takes more even so: as large as it is shown.
        (800, 240, Rgba, (240, 72)),
        (480, 144, Rgba, (240, 72)),
    ] {
        let picture = write(noisy(width, height, channels)).unwrap();
        let is = (picture.width(), picture.height());
        assert_eq!(is, becomes, "{width} by {height}, {channels:?}");
        assert!(picture.png().len() <= MOST_KEPT);
        assert_eq!(dots(&picture).0, channels);
    }
}

#[test]
fn a_photo_is_taken() {
    let picture = clean(PHOTO).unwrap();
    assert_eq!((picture.width(), picture.height()), (108, 144));
    assert_eq!(pieces(picture.png()), ["IHDR", "IDAT", "IEND"]);
    // It is sent again as it is kept, and stays so.
    assert_eq!(clean(picture.png()), Ok(picture));
}

#[test]
fn a_smaller_picture_is_the_mean_of_what_it_was() {
    use png::ColorType::{Grayscale, Rgb, Rgba};
    let small = |width, height, channels, bytes: &[u8], most_width, most_height| {
        let dots = Dots {
            width,
            height,
            channels,
            bytes: bytes.to_vec(),
        };
        let small = smaller::smaller(dots, most_width, most_height);
        (small.width, small.height, small.bytes)
    };
    // Two by two become one, and each colour is its own mean.
    let four = [0, 10, 20, 100, 10, 40, 100, 30, 20, 200, 30, 40];
    assert_eq!(small(2, 2, Rgb, &four, 1, 1), (1, 1, vec![100, 20, 30]));
    // Three become two: the one in the middle is half of each.
    assert_eq!(
        small(3, 1, Grayscale, &[0, 90, 240], 2, 1),
        (2, 1, vec![30, 190])
    );
    // No side is lost, however long the other.
    assert_eq!(small(9, 1, Grayscale, &[7; 9], 2, 2), (2, 1, vec![7, 7]));
    assert_eq!(small(1, 9, Grayscale, &[7; 9], 2, 2), (1, 2, vec![7, 7]));
    // It is never made larger.
    assert_eq!(small(1, 1, Grayscale, &[7], 4, 4), (1, 1, vec![7]));
    // What cannot be seen gives the one beside it no colour, and a faint one gives little.
    let edge = [255, 0, 0, 0, 0, 0, 200, 255];
    assert_eq!(small(2, 1, Rgba, &edge, 1, 1), (1, 1, vec![0, 0, 200, 128]));
    let faint = [200, 0, 0, 50, 0, 0, 200, 150];
    assert_eq!(
        small(2, 1, Rgba, &faint, 1, 1),
        (1, 1, vec![50, 0, 150, 100])
    );
    assert_eq!(small(2, 1, Rgba, &[0; 8], 1, 1), (1, 1, vec![0; 4]));
}

/// What was rubbed out is no more to be found in a picture that was made smaller.
#[test]
fn what_was_rubbed_out_is_in_no_smaller_picture_either() {
    let mut sent = noisy(1024, 1024, png::ColorType::Rgba);
    for (at, dot) in sent.bytes.chunks_exact_mut(4).enumerate() {
        // The right half is green behind nothing.
        if at % 1024 >= 512 {
            dot.copy_from_slice(&[0, 255, 0, 0]);
        }
    }
    let picture = write(sent).unwrap();
    assert_eq!((picture.width(), picture.height()), (144, 144));
    let (_, bytes) = dots(&picture);
    for row in bytes.chunks_exact(144 * 4) {
        assert!(row[72 * 4..].iter().all(|one| *one == 0));
        assert!(row[3] > 0);
    }
}

/// A logo of this colour and see-through around it, a tenth of the whole, with a few dots of another.
fn logo(colour: [u8; 3], others: usize, other: [u8; 3]) -> Vec<u8> {
    let mut bytes = vec![0; 100 * 100 * 4];
    for (at, dot) in bytes.chunks_exact_mut(4).take(1000).enumerate() {
        let [r, g, b] = if at < others { other } else { colour };
        dot.copy_from_slice(&[r, g, b, 255]);
    }
    png_of(100, 100, |_| {}, &bytes)
}

#[test]
fn a_picture_that_is_nearly_all_of_the_shade_of_the_page_is_known() {
    const RED: [u8; 3] = [220, 40, 40];
    let seen = |sent: &[u8]| {
        let picture = clean(sent).unwrap();
        (
            picture.is_seen_on(Screen::Light),
            picture.is_seen_on(Screen::Dark),
        )
    };
    for (colour, light, dark) in [
        ([0, 0, 0], true, false),
        ([20, 30, 45], true, false),
        ([255, 255, 255], false, true),
        ([250, 248, 200], false, true),
        ([120, 120, 120], true, true),
        (RED, true, true),
    ] {
        assert_eq!(seen(&logo(colour, 0, RED)), (light, dark), "{colour:?}");
    }
    // A few dots of another colour do not show it, and a part of it does.
    assert_eq!(seen(&logo([0; 3], 19, RED)), (true, false));
    assert_eq!(seen(&logo([0; 3], 20, RED)), (true, true));

    // Thin and black on white of its own, as a JPEG has it: the white is seen on a dark page, and the
    // writing on a light one.
    let mut page = vec![255; 100 * 100 * 3];
    page[..3 * 300].fill(0);
    let rgb = |bytes: &[u8]| {
        let set = |encoder: &mut png::Encoder<'_, &mut Vec<u8>>| {
            encoder.set_color(png::ColorType::Rgb);
        };
        png_of(100, 100, set, bytes)
    };
    assert_eq!(seen(&rgb(&page)), (true, true));
    assert_eq!(seen(&rgb(&[255; 100 * 100 * 3])), (false, true));

    // So faint that it is nowhere seen, and nothing at all.
    let mut faint = vec![0; 100 * 100 * 4];
    for dot in faint.chunks_exact_mut(4) {
        dot[3] = 9;
    }
    assert_eq!(seen(&png_of(100, 100, |_| {}, &faint)), (false, false));
    let nothing = vec![0; 100 * 100 * 4];
    assert_eq!(seen(&png_of(100, 100, |_| {}, &nothing)), (false, false));
}

/// The grounds are those of the pages.
#[test]
fn a_picture_is_held_against_the_ground_of_the_page() {
    let tokens = include_str!("../../../../console/src/styles/tokens.css");
    let after = tokens.split_once("--ground: light-dark(").unwrap().1;
    let (light, rest) = after.split_once("), ").unwrap();
    let dark = rest.split_once("))").unwrap().0;
    for (screen, says) in [(Screen::Light, light), (Screen::Dark, dark)] {
        let shades = crate::colour::accent_for(&format!("{says})")).unwrap();
        let [r, g, b] = screen.ground();
        assert_eq!(shades.accent.to_string(), format!("#{r:02x}{g:02x}{b:02x}"));
    }
}

/// EXIF that says which way up the dots are, in either order of bytes.
fn says(orientation: u16, big: bool) -> Vec<u8> {
    let short = |one: u16| {
        if big {
            one.to_be_bytes()
        } else {
            one.to_le_bytes()
        }
    };
    let long = |one: u32| {
        if big {
            one.to_be_bytes()
        } else {
            one.to_le_bytes()
        }
    };
    let mut tiff = if big {
        b"MM\0*".to_vec()
    } else {
        b"II*\0".to_vec()
    };
    tiff.extend_from_slice(&long(8));
    // Two tags: one that says something else, and the orientation.
    tiff.extend_from_slice(&short(2));
    for (tag, value) in [(0x0100, 3), (0x0112, orientation)] {
        tiff.extend_from_slice(&short(tag));
        tiff.extend_from_slice(&short(3));
        tiff.extend_from_slice(&long(1));
        tiff.extend_from_slice(&short(value));
        tiff.extend_from_slice(&[0, 0]);
    }
    tiff
}

/// Three dots wide and two high, each a grey of its own:
/// ```text
/// 1 2 3
/// 4 5 6
/// ```
#[test]
fn dots_are_turned_as_each_of_the_eight_ways_says() {
    for (orientation, width, becomes) in [
        (1, 3, [1, 2, 3, 4, 5, 6]),
        (2, 3, [3, 2, 1, 6, 5, 4]),
        (3, 3, [6, 5, 4, 3, 2, 1]),
        (4, 3, [4, 5, 6, 1, 2, 3]),
        (5, 2, [1, 4, 2, 5, 3, 6]),
        (6, 2, [4, 1, 5, 2, 6, 3]),
        (7, 2, [6, 3, 5, 2, 4, 1]),
        (8, 2, [3, 6, 2, 5, 1, 4]),
    ] {
        let dots = Dots {
            width: 3,
            height: 2,
            channels: png::ColorType::Grayscale,
            bytes: vec![1, 2, 3, 4, 5, 6],
        };
        let turned = turn::turned(dots, orientation);
        assert_eq!(
            (turned.width, turned.bytes),
            (width, becomes.to_vec()),
            "{orientation}"
        );
    }
}

/// A phone held upright keeps the dots lying, and says so. Each kind of picture can say it.
#[test]
fn a_picture_that_says_it_lies_on_its_side_is_drawn_upright_and_says_nothing() {
    let note = says(6, true);
    // Two dots side by side: red left, blue right. Turned to the right, red is above.
    let dots = [255, 0, 0, 255, 0, 0, 255, 255];

    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_chunk(png::chunk::eXIf, &note).unwrap();
    writer.write_image_data(&dots).unwrap();
    writer.finish().unwrap();

    let mut webp = Vec::new();
    let mut encoder = image_webp::WebPEncoder::new(&mut webp);
    encoder.set_exif_metadata(note.clone());
    encoder
        .encode(&dots, 2, 1, image_webp::ColorType::Rgba8)
        .unwrap();

    for sent in [png, webp] {
        let picture = clean(&sent).unwrap();
        assert_eq!((picture.width(), picture.height()), (1, 2));
        assert_eq!(self::dots(&picture).1, dots);
        assert_eq!(pieces(picture.png()), ["IHDR", "IDAT", "IEND"]);
    }

    let body = [b"Exif\0\0".as_slice(), &says(8, false)].concat();
    let mut jpeg = PLAIN_JPEG[..2].to_vec();
    jpeg.extend_from_slice(&[0xff, 0xe1]);
    jpeg.extend_from_slice(&u16::try_from(body.len() + 2).unwrap().to_be_bytes());
    jpeg.extend_from_slice(&body);
    jpeg.extend_from_slice(&PLAIN_JPEG[2..]);
    let picture = clean(&jpeg).unwrap();
    assert_eq!((picture.width(), picture.height()), (12, 16));
}

/// What cannot be read leaves the dots as they are.
#[test]
fn a_note_that_cannot_be_read_turns_nothing() {
    let good = says(6, false);
    for end in 0..good.len() {
        // Cut off anywhere before the value is whole.
        let cut = turn::orientation(&good[..end]);
        assert!(cut == 1 || end >= good.len() - 4, "{end}");
    }
    for (at, byte) in [(0, b'X'), (4, 0xff), (8, 1), (30, 9), (30, 0)] {
        let mut bad = good.clone();
        bad[at] = byte;
        assert_eq!(turn::orientation(&bad), 1, "{at} {byte}");
    }
}

#[test]
fn a_broken_picture_is_refused() {
    let dots = noise(20 * 20 * 4);
    let whole = [
        png_of(20, 20, |_| {}, &dots),
        lossless_webp(20, 20, &dots),
        PLAIN_JPEG.to_vec(),
        PROGRESSIVE_JPEG.to_vec(),
        LOSSY_WEBP.to_vec(),
        SEE_THROUGH_WEBP.to_vec(),
    ];
    for sent in &whole {
        // Cut off in the middle of its dots, and near its end.
        for length in [sent.len() / 2, sent.len() * 9 / 10] {
            assert_eq!(
                clean(&sent[..length]),
                Err(Refused::Broken),
                "{length} of {:?}",
                &sent[..12]
            );
        }
    }
    let mut garbled = whole[0].clone();
    let middle = garbled.len() / 2;
    garbled[middle] ^= 0xff;
    assert_eq!(clean(&garbled), Err(Refused::Broken));

    assert_eq!(clean(&says_png(0, 1)), Err(Refused::Broken));
    assert_eq!(clean(&riff(&[vp8(0, 5)])), Err(Refused::Broken));
    assert_eq!(clean(&riff(&[])), Err(Refused::Broken));
    assert_eq!(clean(b"\xff\xd8\xff"), Err(Refused::Broken));
    assert_eq!(clean(b"\x89PNG\r\n\x1a\n"), Err(Refused::Broken));
}

/// All of its dots are there, and what closes the file is not, or not all of it.
#[test]
fn a_png_that_ends_before_its_end_is_refused() {
    let whole = plain_png(3, 3);
    assert!(clean(&whole).is_ok());
    // The last piece is 12 bytes: none of it, half of it, all but one.
    for short in [12, 6, 1] {
        let cut = &whole[..whole.len() - short];
        assert_eq!(clean(cut), Err(Refused::Broken), "short by {short}");
    }
}

/// So that what the worst file costs is paid once, however many are sent.
#[test]
fn a_picture_waits_for_the_one_before_it() {
    let (done, is_done) = std::sync::mpsc::channel();
    let turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let second = std::thread::spawn(move || done.send(clean(&plain_png(1, 1))));
    // Alone it takes well under a millisecond.
    assert!(is_done.recv_timeout(Duration::from_millis(500)).is_err());
    drop(turn);
    assert!(
        is_done
            .recv_timeout(Duration::from_secs(60))
            .unwrap()
            .is_ok()
    );
    second.join().unwrap().unwrap();
}

/// Every refusal says what it is in words and has a code of its own.
#[test]
fn every_refusal_says_what_to_do() {
    let all = [
        Refused::TooManyBytes,
        Refused::TooManyWebpBytes,
        Refused::OtherKind,
        Refused::Animated,
        Refused::TooWide,
        Refused::Broken,
    ];
    let codes: std::collections::BTreeSet<_> = all.iter().map(|one| one.code()).collect();
    assert_eq!(codes.len(), all.len());
    // The sentences name the limits.
    assert!(
        Refused::TooManyBytes
            .to_string()
            .contains(&format!("{} KB", MOST_BYTES / 1024))
    );
    assert!(
        Refused::TooManyWebpBytes
            .to_string()
            .contains(&format!("{} KB", MOST_WEBP_BYTES / 1024))
    );
    assert!(
        Refused::TooWide
            .to_string()
            .contains(&format!("{MOST_SIDE} pixels"))
    );
}

fn damaged() -> impl Strategy<Value = Vec<u8>> {
    let seeds = prop::sample::select(vec![
        PLAIN_JPEG.to_vec(),
        PROGRESSIVE_JPEG.to_vec(),
        CMYK_JPEG.to_vec(),
        INTERLACED_PNG.to_vec(),
        LOSSY_WEBP.to_vec(),
        SEE_THROUGH_WEBP.to_vec(),
        MOVING_WEBP.to_vec(),
        lossless_webp(9, 9, &noise(9 * 9 * 4)),
        plain_png(9, 9),
    ]);
    let changes = prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..12);
    (seeds, changes).prop_map(|(mut sent, changes)| {
        for (at, byte) in changes {
            let at = at.index(sent.len());
            sent[at] = byte;
        }
        sent
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// No file makes it panic, and what it takes is within the limits.
    #[test]
    fn a_damaged_picture_is_refused_or_drawn_anew(sent in damaged()) {
        if let Ok(picture) = clean(&sent) {
            prop_assert!(picture.width() <= MOST_SIDE && picture.height() <= MOST_SIDE);
            prop_assert!(picture.png().len() <= MOST_KEPT);
        }
    }
}
