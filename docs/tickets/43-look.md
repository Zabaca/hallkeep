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

## The plan (2026-12-28, on paper; nothing built)

Where this differs from "Build" above or from ticket 40's row, this is the proposal and the difference is named under "For the lead".

**One rule carries it.** A sign-in page has two sides. Where somebody types, presses, or reads that something is wrong is the answer side. **Nothing of a look is ever there but the colour,** and Hallkeep's sums choose what is written on it. A picture, a line and links stand on the question side only, in boxes of a fixed size. (Since 2027-01-01 the links come last on the page, so that by Tab the way in comes first: under the question on a wide screen, and on a phone below the answer side, which ends before them.)

### What somebody sees

```
 question side                           answer side (the colour)
 [picture, at most 240 x 72]             [ Use your passkey        ]
 Northwind Dental                        [ Another way             ]
 Sign in to open Notes
 | Northwind Dental says
 | Welcome back. Lost? Ask the front desk.
 Help . Terms . Privacy
 Not expecting this page? Close it. Nothing has been sent to Notes.
 Notes asked for this sign-in. It is Northwind Dental's, at login.example.com.
```

At 360 px the question side stands above the answer side, so the last line is right over the buttons. The picture is at most 48 px high there.

| Look | What is different |
|---|---|
| None | Today's page, with the last line added |
| A usual one | A picture, the colour, a line, links |
| An ugly one: white or neon, a picture of 1024 x 1024 that shows a form, 120 capitals | The picture is a stamp of 72 px that nobody can type into. The text on the colour still reads. A white colour has no edge against a light page; the buttons keep their borders. The line is in a quoted bar under "... says" |
| Dark | The same colour in both. The dark picture when there is one, else the light one |

**The line that says whose sign-in this is** is Hallkeep's own words and the last thing on the question side: the app, the organization that owns it, and the address of this server. With no app: "This is the sign-in at login.example.com." No look comes after it, and what is before it has a fixed size. So:

- **A name that says "Hallkeep":** there is no name of its own in a look. The page shows the organization's title and the app's, which are what the log, the console and every approval show, under the rule for lookalikes. The last line has this server's address, which no title can be.
- **A line that reads like one of our errors:** our errors are boxes on the answer side. The line is on the other, quoted, under the organization's name. It is one line of at most 120 characters, without hidden marks and without anything that could be a link (`could_be_a_link`).
- **A picture that shows a form:** 72 px high, on the side where nothing is typed, with `alt=""`.

### Which page takes whose look

| Page | Look |
|---|---|
| Sign in and its steps (passkey, password, code, second step, choose an organization), going on, no access, sign out asked by an app, the SAML answer, a test sign-in | The app's, field by field over its owner's. A customer's own look is never shown on a maker's app |
| Sign in with no app | The only organization's. With several, none |
| Invitation and join | The inviting organization's; from 43g the app's, when the invitation brings an app |
| My apps | The person's organization's when they belong to one, else none |
| How you sign in, "I cannot get in" and what follows, approvals, letting an agent in, setup, every error page | **None, ever.** They decide about Hallkeep itself, and an error is never framed by somebody's picture |

The pages are made by the server, so nobody sees a page before it knows its app. A request that is over or was begun in another browser is drawn as a sign-in with no app. An unknown `client_id` gives an error page, which is plain.

### How it reaches the page

- **Colour:** `<link rel="stylesheet" href="/assets/{version}/look/1a7f64.css">`, after `tokens.css`. The sheet is a sum on the colour in its address (`accent_for`): no database, no walls, kept for ever.
- **Pictures:** `<picture>` with a `prefers-color-scheme` source, from `/look/picture/{organization}/{hash}.png`, with `width` and `height` so that nothing jumps. `image/png`, `nosniff`, `default-src 'none'`. A browser may keep it for a day; after a change the page names another address. A picture that no look names any more is removed with that change, and its address says 404.
- **Policy:** the sign-in pages gain `img-src 'self'`. Nothing inline, as before, but the picture that waits on the page of one approval, which alone also has `data:`.
- **Cost:** nothing without a look. With one, a sheet of some 300 bytes and a picture of at most 200 KB, each fetched once. Measured in 43c and 43d.

### Setting it

Simple: picture and colour. Under "Advanced": dark picture, line, addresses for help, terms and privacy. An app's look is set by who may change the app, the organization's by its admins.

| By | How |
|---|---|
| API | `GET`/`PATCH /organization/look` and `/apps/{app}/look` (colour, line, `help_address`, `terms_address`, `privacy_address`); for an app also what is shown after the two are put together. `PUT`/`DELETE .../look/picture` and `.../look/picture-dark`, the file as the body, at most 512 KB |
| Command | `hallkeep look show [--app NAME]`, `hallkeep look set [--app NAME] --colour C --picture FILE ...`, `hallkeep look clear [--app NAME] colour` |
| File | `[organization.look]` and `[apps.NAME.look]`: colour, line, addresses. **No pictures,** and applying a file never touches one |
| Agent | `plan_changes` for what a file holds, the command for pictures |

An address is `https`, without a name or password in it. A colour is kept as `#rrggbb`. Each upload is read on a thread that may block, one at a time for each organization before it waits for the one turn of the program, and an organization has a limit on uploads an hour. A JPEG, PNG or WebP with an EXIF turn is turned before the EXIF is dropped.

**What waits for a person when an agent does it** (a new risk, `changes_sign_in_page`): a picture, the line or an address that is set or changed. The approval shows the old and the new picture, the line and the whole addresses. A colour does not wait, since it cannot say anything, and neither does taking something away. As with every risk, a person who does it themselves has to have signed in just now.

### Tables (migration 0054)

`looks` (organization, app or none; colour, line, three addresses, two hashes; one for each pair) and `pictures` (organization, hash, PNG, width, height). `organizations.look` goes. Written by the organization that owns it. Read one at a time: with the app (`find_app`), by a member of the organization, and with an invitation; no purpose lists them across organizations.

### Tests that have to be looked at anew

- The last line is on every door page, so all journeys in three browsers and the one without script run anew; words that now stand twice break selectors.
- New: six looks, over every page that takes one, light and dark, at 360 and 1280 px: axe finds nothing; with the worst look the passkey button is on the first screen at 360 x 740; nothing of a look is inside the answer side; a page that takes none has none. Pictures of them for the owner.
- The policy of every page, held again: nothing inline, pictures from here alone.
- The conformance suite runs without a look and should not notice.

### R59

A picture that is broken, huge or another kind, SVG among them; a colour that cannot be read; an address that is not `https` or has a password in it; a line with a link, hidden marks or a second line; anything of a look but the colour on the answer side; a door page without the line that says whose sign-in it is; a look on an error or approval page; a look of another organization changed, or listed; an agent changing what a page shows without a person.

### The cut

| Part | What | Lines, about |
|---|---|---|
| **43b** | The last line on the door pages. No data | 250 |
| **43c** | Migration 0054; colour and the three addresses by API and command; the sheet; the links; the approval for addresses. **41 gets terms and privacy here** | 1,400 |
| **43d** | Pictures: upload by API and command, the EXIF turn, the limits, serving, `img-src`, the pages, the approval page | 1,300 |
| **43e** | The line of text; the file and its export; agents | 900 |
| **43f** | Console: the form, "Advanced", a small view at phone width that follows the form (the colour at once, a picture once it is saved), and what is lost of a colour profile | 1,200 |
| **43g** | An invitation that brings an app takes the app's look. After 42c (PR 214) | 150 |
| **43h** | Letters: the organization's name and colour, no picture; the six looks and their pictures | 500 |

Each can go to `main` alone. A second language is not in it.

### For the lead

1. **No name in a look** (the ticket and 40 have one). A second name beside the title is what a lie is made of, and whoever wants another writes the title.
2. **A kept picture is at most 200 KB,** not 1 MB as 43a has it: everybody who signs in loads it. A logo of 1024 px is well under.
3. **No pictures in files.**
4. **A colour never has to be moved** (43a), so nobody is told that it was.
5. **Letters take no picture:** one from our address would tell when a letter is read, and one inside each letter adds up to 200 KB to it.
6. **41** should read `terms_address` and `privacy_address` from the look and keep no columns of its own for them (40's row for 41 has them too). What somebody agreed to is 41's.
7. **42's customer console in the app's look** can read what is shown for an app that is open to the organization; it is on the sign-in page for anybody anyway.
8. **Lengths:** organization and app titles may be 200 characters, so the last line can be long. It is not a look's doing and it stays whole.

## Result of 43b (2026-12-28): whose sign-in this is

**What works.** Every page that is a question and its answer says last under its question whose sign-in it is: "This is the sign-in at login.example.com. It is for Notes, an app of Northwind Dental." on the way to an app (asking to sign in, password, code, second step and setting one up, going on, no access, the yes, the address, choosing an organization, the answer to a SAML app), and "This is the sign-in at login.example.com." everywhere else. The address and Hallkeep's words come first, before anything that somebody else wrote; both titles stand in `<bdi>`, set heavier and each on a ground of its own with an edge where colours are forced, so that a title that repeats the line is still seen to be a title, whatever letters it is written in. The address is that of the installation as setup stored it.

**Built.** `Line` in `signin` and `line.html`; `Waiting::owner_of`, asked in one with all others that ask at that moment (`waiting::app_owners`, among the strangers' questions), and in one trip to Postgres however many organizations the apps are of. No migration.

**Looked at** with titles of 200 characters, at 360 x 740 and 1280 x 800. As main drew it, such a heading alone pushed the passkey button far off a phone's first screen. So the heading of the sign-in page and the name at its top are cut short on the screen (the last line says both whole, and a screen reader hears the heading whole), and the note says "the app" for a title of more than 40 characters. The button then begins at about 600 of 740, in left-to-right and right-to-left letters; `app.spec` keeps it there. With 200 of the widest letter and no space it begins at about 780: one short scroll.

**Decided.** Signing out by an app says the line without the app: it is no sign-in to the app. So do "I cannot get in" and what follows. Error pages say no line, since they are not a sign-in and can be drawn when nothing is known. Who knows an app's client id and one of its addresses now learns the title of the organization that it belongs to (CONTEXT.md, "Short name").

**Left.** 42's invitation of a first owner says "This is the sign-in at"; whether it names the app is asked with 43f.

## Result of 43c (2026-12-28): a colour and three links

**What works.** An organization, and each of its apps, has a colour and addresses for help, terms and privacy: `GET` and `PATCH /look` and `/apps/{app}/look` under an organization, and `hallkeep look show`, `set` and `clear`, with `--app` for an app. An app's own stands over its organization's, part by part. The pages that the table above names show them, the links on the side of the question and nothing but the colour on the side of the answer. An address that an agent sets or changes waits for a person, who reads it whole; a colour, and taking anything away, do not wait.

**For 41.** `Waiting::of_app(app)` gives the terms and privacy addresses that the app's pages show (`look.terms_address`, `look.privacy_address`), in the same question that names its owner.

**Built.** Migration 0054: `looks` and `pictures`, and `organizations.look` is gone. `hallkeep_core::Look`, `store/src/looks.rs`, the sheet of a colour at `/assets/VERSION/look/RRGGBB.css`, the entry `look_changed`, the risk `changes_sign_in_page`. A colour is checked by the sums of `hallkeep-look`, which `config` and `signin` may now use.

**Looked at** at 360 x 740 and 1280 x 800, light and dark, with a white, a black and a neon colour: the passkey button stays on a phone's first screen, also with titles of 200 characters and all three links. The colour leaves the words of the line, and the grounds of its titles, as they are without one (`app.spec`, with the forged title of 43b).

**Decided.** A colour is kept as the accent that it comes to, written `#rrggbb`. A link opens where the page is, and tells where it came from to nobody. A page that sets up somebody's own passkey, password or second step takes the look of an app that is being opened, and never that of the only organization, since it is also reached from "how you sign in". A test sign-in signs in before the app is looked up, so those pages look as a sign-in for no app does.

**Left.** Pictures (43d); the line of text, a configuration file and agents' plans (43e: until then a file holds no look, `LEFT_OUT` in `shape.rs`); the console form (43f).

## Result of 43d (2026-12-28): pictures

**What works.** An organization, and each of its apps, has a picture and one for dark screens: `PUT` and `DELETE` on `/look/picture` and `/look/picture-dark` under an organization and under `/apps/{app}`, the file as the body or `{"picture": base64}`, and `hallkeep look picture FILE [--dark] [--app NAME]` and `look remove-picture`. It stands on the question side of the sign-in page and of its steps, of an invitation and join, of going on, choosing an organization and signing out, above the name, at most 240 by 72 and on a phone beside the name at most 144 by 40. It is given out at `/look/picture/{organization}/{hash}.png` to anybody, as `image/png` under `default-src 'none'; sandbox`, kept a day. An agent's picture waits for a person, whose page shows the one that is there and the one asked for.

**How large.** At most 512 KB sent (WebP 128 KB), 1024 a side, 200 KB kept. A logo of 480 by 144 with a soft ground is kept at 3 KB. A page loads one of the two, once a day.

**Built.** The EXIF turn and the 200 KB in `hallkeep-look`; the pictures in `store/src/looks.rs` (table of 0054, no new migration); the routes in `api/src/looks.rs`, where a route can say that its body may be a picture file, which is read as the JSON that holds it, so that approvals and replays go on as they were; `signin` `picture.rs` and `place.html`; `img-src 'self'` on the sign-in pages. A picture is drawn one at a time, in the line of its caller and organization, and an organization sends at most 30 in an hour (counted by each copy of the server on its own, as letters are).

**Found on the way.** The page of somebody's apps and the one that asks about signing out read the whole look as a person, who cannot see pictures: with a picture set they failed. It reads the colour alone now.

**Decided.** Setting a picture is a command of its own, `look picture`, not a flag of `look set`: one command stays one request, with one version and one yes. The page of somebody's apps shows no picture. A picture for dark screens alone is shown on dark screens alone. The same file sent twice is one picture.

**With real files** (a turned photo, a wide logo, a transparent one, at 360 px): the photo stands upright. A photo at a phone's own size is refused, and so is one of 600 by 800 and 42 KB as a JPEG: drawn anew as a PNG it is over 200 KB. One of 300 by 400 is taken. The refusal says so, and to send a photo of some 300 by 400; the limits of a file are said only to one that may be over them. Making it smaller ourselves is not done.

**A yes sees all of it.** Writing in the colour of a light ground is an empty strip there and is read on a dark screen. So the page where a person answers shows each picture that is not the one for dark screens on both grounds, and as large as anybody will see it, on a phone too. Zoomed in on a phone, the name goes under the picture where no room is left beside it. The page holds the picture that is asked for in itself, so it is drawn once for each load and no picture that failed to come is asked about: where it cannot be drawn, the page says so and offers no yes. There is no address of its own for a picture that waits.

**Ended.** Nothing of the look of an organization that has ended is shown or given out, its pictures included, and a page of a sign-in that was begun before takes no other organization's look.

**Not looked at.** A picture with a wide gamut. The pages with a picture were walked once by hand in Firefox and WebKit; the journeys that stay run in Chromium.

## Result of 43e (2026-12-28): the line of text, and a look in a file

**What works.** An organization, and each of its apps, has a line of its own words: `line` on `PATCH /look` and `/apps/{app}/look`, `hallkeep look set --line`, `look clear line`. It is quoted on the side of the question, under "Northwind Dental says", on the pages that take the look. A configuration file holds `[organization.look]` and `[apps.NAME.look]`: colour, line and the three addresses, "" to take one away, and no pictures. An export writes what is set. An agent's plan that sets or changes a line or an address waits for a person, as the change does by hand.

**Refused:** more than 120 characters, a second line, marks that turn the writing, and anything that could be read as a link, an address or a number to call (`could_be_a_link`, the rule of names in letters).

**Built.** `values::look_line`; the column was 0054's, so no migration. A file's look is a step of a plan of its own, `ChangeLook`, after the apps are added, which writes the same entry as by hand and is judged by it. A change by hand of an organization or app that a file sets now says so for its look too.

**Looked at** at 360 x 740. Whose words they are is always said by name, cut to one line on the screen where the title is long: a page can have no other line that names anybody, as the one that asks about signing out. With ordinary titles, the longest line and three links the passkey button begins at about 550 of 740. With titles of 200 characters and the longest line of words at once it begins at about 720 to 740, and with a line all in capitals at about 790 to 810: one short scroll (`app.spec` holds the first two).

## Result of 43f (2026-12-29): the look in the console

**What works.** Under Settings, "Look of the sign-in pages", an admin sets the organization's picture and colour, and under "Advanced" the picture for dark screens, the line of text and the three addresses. An app's page says what is set for it and opens the same form for it beside the list, for whoever may change the app. A picture is sent as soon as it is chosen. Beside the form, or under it where there is no room, stands the sign-in page itself at the width of a phone: a colour shows in it before it is saved, and everything else once it is.

**The view is the real page.** Two reads, `GET /look/preview` and `/apps/{app}/look/preview`, with `?colour=` for one that is not saved, answer with the page drawn by the sign-in page's own template, with nobody's form token or request, no script and no word to a browser without one. The console shows it in a frame that runs no script and sends no form, which the keyboard does not enter. No policy of any page changed: a sign-in page is still framed by nobody, and the frame holds a document that the console got from the API.

**Built.** `signin::preview`, handed to the API as `DrawsPreview`, as SAML's keys are; `console/src/look`. An app's look is a thing of its own (`app-look.<id>`), so that an app's page keeps one "Advanced" and one "Save".

**Looked at** at 360, 1100 and 1440 px, light and dark; `console-look.spec` holds both forms to WCAG AA and to no sideways scroll. The frame was tried in Chromium, Firefox and WebKit under the console's policy; the console's journeys run in Chromium.

**Left.** The view shows the first step of a sign-in only. With several organizations no page without an app takes an organization's look, so its view is what its apps without a look of their own show, without an app's name on it. An invitation that brings an app takes the app's look from 43g.

## 43g: an invitation that brings an app (on paper; after 42c, PR 214)

**What somebody sees.** Where an invitation brings an app, its pages (the invitation, joining with a passkey or a password, and the page shown again when something is new) look as that app's sign-in does: each part that the app has set, over the look of the organization that owns it. Never the look of the organization that they are invited to, also when it is a customer made for that app and has set one. The line stands under the title of the app's owner, whose words they are, not under the organization that they join. The question and what `brings.html` says are as they are. An invitation that brings no app is as now.

**How.** `brought_app` (42c) gives the app and its owner besides their titles, and the look is read as the sign-in page of an app reads it (`apps_shown`), only for an invitation that brings one; then `frame.looking(look, owner)`. It is one more read on a page that anybody with a link can ask for, so the reads that are asked at one moment stay one.

**To hold.** The app's colour, picture and line on all these pages, the line under the owner's title; an app with nothing set shows its owner's look, and an owner with nothing set shows none; a customer's own look is on none of them; an app that is no longer open to the organization brings no look.

## Result of 43g (2026-12-29): an invitation that brings an app

**What works.** As above: the invitation, joining with a passkey or a password, and the page shown again when something is new take the app's look over its owner's, the line under the owner's title, and never the look of the organization that is joined. An app that is no longer open to the organization brings none. Today only making a customer brings an app with an invitation.

**Built.** `Invited.look` became `Invited.shown`, a look and whose it is, which the store fills: after the links that are asked at one moment are found, `apps_shown` is asked once for the apps that they bring, and not at all where none does. So every page takes it from one place.

**Held by** `look::an_invitation_that_brings_an_app_looks_as_the_app_does` (part by part, signed out and in) and `invitations::the_password_page_and_something_is_new_look_as_the_app_too`.

**Left.** An app that is removed between the two reads leaves the page with no look.

## Result of 43h (2026-12-29): letters, and six looks

**The letter of an invitation** has, at its top, the title of whose look it is, on their colour where they have one, and the button is in that colour: the same answer as the invitation's page (`shown`), read by the same read when the letter is sent, so also an invitation that is sent again and one that brings an app. The subject names the sign-in's address beside the title, which is cut there at 60 characters, and the last line of the text says it too. No picture and nothing that a mail program loads; the colour is painted only through `accent_for`, the same in light and dark, and the plain part says the title and all else. The address under the button is written out.

**No other letter has a look.** A code or a recovery link that somebody asked for by an address goes out before anybody has said whose it is, or to somebody unknown, and the two may not differ by it (R13). A recovery, a request that waits and the test lead to pages that take none. The answer to what somebody asked for is Hallkeep's own, names no organization, and leads to My apps, whose colour depends on the session.

**Six looks,** one ugly on purpose (neon, a picture of a form 1024 px square, 120 capitals, three links), are walked by `looks.spec` over the invitation and joining, signing in by passkey, password, code and second step, choosing, no access, signing out and My apps, at 360 and 1280 px, light and dark: axe finds nothing, nothing but the colour is on the answer side, and nothing scrolls sideways. With each the passkey button is whole on the first screen at 360 x 740 (the ugly one ends at 674). `PICTURES=folder` leaves a picture of each; they are 25 MB, so they are not in the repository.

**Left.** Signing up to an app shows no look, where signing in to the same app does. Not walked with the six: the other steps that can follow a sign-in, going on, the SAML answer and the test sign-in. The console's view shows the first step of a sign-in only.

