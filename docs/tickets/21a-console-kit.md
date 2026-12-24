# 21a. The console's kit

**Outcome:** the parts every console screen is made of, in the chosen look, tried on a page of their own. No server is needed and none is called.

**Read:** `docs/design.md`; ADRs 0005, 0008; `docs/research/console-and-pages.md`. The look is design C: `git show origin/20-design-c:design/c/README.md`, and its HTML, CSS and `shots/`. The corrections, ruled lines and address comparison are design A's: `origin/20-design-a:design/a/`.

**Owns:** `console/`, its CI job, `.gitignore`.

## Build

- `console/`: Vite, React, TypeScript in its strictest setting, package manager `bun`, versions pinned by the lock file. Plain CSS with the tokens as custom properties (no CSS framework). `react-aria-components` for what is hard to make accessible (menus, dialogs, comboboxes, tabs, tables), dressed in our look. Few dependencies: name each new one in the Result with its reason and its size.
- **`tokens.css`:** colour, type, space, radius, motion; light and dark; one accent that means "this waits for you", which an organization can set. From any colour given it works out readable text on it, and says so when it cannot. The sign-in pages will use the same file, so it stands alone.
- **The frame:** the bar with Home, Apps, People, More; the line that finds things (its look and keyboard behaviour, given results by the caller); the list with the thing beside it on wide screens and over it on narrow ones, where back and Escape return to the same row; not found; not allowed; offline.
- **Parts:** mark and name of a person, agent, group, app, file; the request that waits for a yes, and the same once answered; a sentence of the audit log; ruled list; table that lines up and becomes lines on a phone; form with fields, help, an error tied to its field and one for the form, "not saved yet"; Advanced, closed, with its count and "not the usual"; a value to copy; a secret shown once; two addresses compared part by part; a plan's change as a correction; steps of a test sign-in; buttons that say what they do, with waiting and failed; confirmation that names what will be lost; loading, empty and failed for every part that shows data; times in the reader's own zone with the exact one on hover and focus.
- **Errors** come in as `{ code, title, detail, fix, field, reference }` and one part shows them.
- **A page of every part** in every state, in both themes, at `/kit` in development only. Browser tests walk it: axe for WCAG AA, every part by keyboard, 360 px without sideways scroll, reduced motion, screenshots kept for comparison.
- Words live beside the parts in one file each, so that they can be translated later.

## Done when

`bun run check` (types, lint, tests, build) is clean here and in CI. The parts' page has been looked at in both themes and both widths and put right where it is poor. The built kit with React is under 150 KB compressed, or the Result says what it is and why.

## Result

`console/` holds every part and the frame in the list above, `tokens.css`, and `/kit` in development with every part in every state plus Home, Apps and People made from them. CI job: `.github/workflows/console.yml`. A change to `console/` alone no longer runs the Rust jobs.

**Measured.** Kit with React: 141.2 KB gzip (React 65.7, React Aria's parts 56.2, ours 12.8, CSS 6.5), of 150. Two typefaces and a mono add 69 KB. `bun run check`: 18 unit tests and 111 browser tests; axe (WCAG 2.2 AA) and sideways scroll on every view and every overlay at 360 and 1440 px, light and dark.

**New dependencies.** Shipped:

| Name | Why | Shipped, gzip |
|---|---|---|
| react, react-dom | the console's framework | 65.7 KB |
| react-aria-components | menu, combobox, dialog, popover | 56.2 KB |

Build and test only, nothing shipped (installed size): vite 2.6 MB and @vitejs/plugin-react (build, dev server), typescript 34 MB with its native compiler (types), @biomejs/biome 73 MB (lint and format), @playwright/test 19 MB (browser tests), @axe-core/playwright with axe-core 3.4 MB (the WCAG check), @types/react, @types/react-dom, @types/bun (types).

**Decided here.**

- The table is a plain `<table>`, not React Aria's: that one costs 16 KB and goes over 150, and a table that shows and opens needs no arrow keys. No tabs: no part in the list has them.
- The tooltip on times is our own, a few lines.
- React Aria ships with English only; `vite.config.ts` drops its other languages (7 KB).
- An organization's colour may be `#rgb`, `#rrggbb`, `rgb()`, `hsl()` or `oklch()`. A see-through or unread colour is refused with a code.
- A compared address spells out spaces, direction marks and non-ASCII letters as `<U+0020>`, so two addresses that look alike do not pass as alike.
- On Home the log shows the sentence alone (`compact`), since the sentence already says who.
- Typefaces are design C's (Atkinson Hyperlegible Next and Mono, OFL).
- Screenshots are not in the repository: `bun run shots` makes them, and CI keeps them with each run.
- axe's `aria-hidden-focus` is off while the finding line's results are open: React Aria hides the page behind them, and a test shows Tab closes the list and gives the page back.

**Left, and weak.**

- Browser tests run Chromium only. No Safari, no Firefox, no real screen reader.
- Words are in one file beside each part, but nothing loads a second language yet, and times are fixed to `en-GB`.
- The bar's links are plain links; the screens bring the router.
- Ticket 04 keeps its tokens at `crates/signin/assets/tokens.css`, and ADR 0008 asks for one file. Ours is `console/src/styles/tokens.css` and imports nothing (the sign-in pages also need `fonts.css`). Whoever lands second points one at the other. An organization's colour on a sign-in page needs `accentFor`'s sums on the server too.
