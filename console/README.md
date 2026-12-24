# console

The parts every screen of the console is made of, and a page that shows them all. No screen of the console itself is here yet, and nothing here calls a server.

## Run it

```
bun install
bun run dev        # then open http://localhost:5173/kit
bun run check      # types, lint, unit tests, build, size, browser tests
bun run shots      # pictures of every part at 360 and 1440 px, light and dark, in shots/
```

The browser tests need Chromium once: `bunx playwright install chromium`.

`/kit` exists in development only. Its views are `?view=parts`, `home`, `apps`, `people`, `not-found`, `not-allowed` and `offline`; `?theme=light` or `?theme=dark` fixes the theme.

## Where things are

| Path                                 | What                                                                                                              |
| ------------------------------------ | ----------------------------------------------------------------------------------------------------------------- |
| `src/styles/tokens.css`              | colour, type, space, radius, motion, light and dark. It imports nothing, so a page outside the console can use it |
| `src/styles/fonts.css`, `src/fonts/` | the two typefaces and their licences; goes with `tokens.css`                                                      |
| `src/theme/accent.ts`                | an organization's colour: `accentFor(colour)` gives the accent's properties, or says why it cannot                |
| `src/kit/`                           | the parts; `src/parts.ts` lists them                                                                              |
| `src/frame/`                         | the bar, the finding line, the list with the thing beside it, the dead ends                                       |
| `src/kit-page/`                      | the page at `/kit`; its data is made up                                                                           |
| `e2e/`                               | the browser tests                                                                                                 |

## Rules

- The words a part shows are in `<Part>.words.ts` beside it, never in the part.
- Every part that shows data takes a `Load` (loading, empty, failed, ready).
- An error is a `Problem` (`{ code, title, detail, fix, field, reference }`) and `ProblemView` shows it.
- The accent means "this waits for you" and nothing else.
- React Aria comes with English only (`vite.config.ts`). A second language brings its file back there.
- The kit with React stays under 150 KB compressed; `bun run size` fails above that.
