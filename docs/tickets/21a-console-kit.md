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
