# 43. The look of each organization and app

**Outcome:** the sign-in page looks as if it belongs to the app, and cannot be made to deceive or be unreadable.

**Read:** ADR 0008, `docs/design.md`, result of 21a (`accentFor`).

**Owns:** its modules in `store`, `api`, `console`; the templates' styles.

## Build

- Name, picture (light and dark), one colour, a line of text, links for help, terms and privacy. An app's look wins over its organization's, field by field.
- **One colour** gives all shades by the same sums on the server as in the console (one file of cases that both test against). A colour that cannot be read on is moved until it can, and the person who chose it is told.
- **Pictures** are read, limited and written anew as PNG; no SVG from outside. Served from an address of their own with a policy that runs nothing.
- **What cannot be changed:** the address bar's truth. The page always shows small and plain whose sign-in this is and which app asked. No CSS, no HTML, no script from an organization.
- Mails take the same look. A live view beside the form, at phone width too.
- Words of the pages in more than one language: the ground for it, English and one more, chosen by the browser and fixable by the app (`ui_locales`).

## Done when

Pictures of six looks, one of them ugly on purpose, over every page, with axe finding nothing. Broken, huge and disguised pictures are refused.

## Result of 43a (2026-12-27): pictures and colour, which nothing calls yet

The crate `crates/look`, two sums with no database and no requests.

**Pictures** (`picture::clean`). PNG, JPEG and WebP, told by how the file begins. Written anew as PNG with three pieces in it (header, dots, end). Palettes and deep dots become 8 bits; see-through stays. A dot that lets all through is written without a colour: what somebody rubbed out in an editor is often still there under it.

| Limit | How much |
|---|---|
| Bytes sent | 512 KB; WebP 128 KB |
| Sides | 1024 pixels each |
| PNG that is kept | 1 MB |
| Read at once | one picture |

**Decoders**, all MIT or Apache-2.0 (zune also Zlib), pure Rust, none with an advisory in RustSec or GitHub's database (asked on 2026-12-27): `png` 0.18.1, `zune-jpeg` 0.5.19, `image-webp` 0.2.5. New in the lock file with them: `fdeflate`, `zune-core`, `byteorder-lite`, `quick-error`, a second `miniz_oxide`. Linked into the program they add 0.74 MB (stripped release build on a Mac, 39.0 to 39.8 MB); the `image` crate, which wraps the same, was not taken.

**Two things that `image-webp` does, found by reading it:**

- A lossy frame is unpacked at the size that the frame states and only then compared with the size of the picture. So every frame's size is checked before the decoder sees the file.
- A lossless stream states how many tables follow, and the decoder makes room for each before it finds that the stream is short. A made-up file of 512 KB took 335 MB, one of 128 KB 85 MB. Hence the lower limit for WebP.

**Colour** (`colour::accent_for`). The same sums as `accentFor`; `crates/look/cases/accent.json` (279 colours and ways of writing) is read by the tests of both. Every one of the 16,777,216 colours was given to both once and the results were the same. Text reads at WCAG AA on every colour, so there is none to move: "a colour that cannot be read on is moved" has nothing to do with these sums.

**Run:** `cargo +nightly fuzz run picture -- -rss_limit_mb=512`: 1.68 million files in 7 minutes, no crash.

**Left for 43**

- A photo from a phone says in its EXIF which way is up. That is not read, so it is kept lying on its side.
- A colour profile is dropped, so a picture in a wide gamut looks a little duller.
- Call `clean` from a thread that may block: it can take a moment, and it takes turns.
- A white or very light accent has no edge against a white page. Text on it reads; whether the button can be seen is for the screen.

## From the reading of 43a (PR 150)

- A picture can be made whose clean PNG holds `<script>` in its bytes. So it is served as `image/png` with `nosniff`, from its own address, and never by what it says it is.
- Pictures wait for one another: a hundred of the worst from one admin hold up everybody else's for some 27 s. One organization waits for itself, not for the others.
- `--on-accent-soft` on `--accent-hover` can fall to 3.77 to 1. Nothing puts the two together today, and nothing may.
- A photo from a phone lies on its side when its EXIF turn is dropped with the rest: turn it first. Colour profiles are dropped; say so beside the field.
