# console

The console of Hallkeep, which the program serves under `/console`. The parts every screen is made of are in `src/kit` and `src/frame`; `/kit` shows them all, in development only.

```
bun install
bun run check          # types, lint, unit tests, build, size, the parts in a browser
bun run dev            # http://localhost:5173/kit, and the console over a server on this machine:
HALLKEEP_LISTEN=127.0.0.1:8080 HALLKEEP_PUBLIC_ADDRESS=http://localhost:5173 hallkeep serve
../scripts/test-browser console   # the console in the real program; SHOTS=1 takes pictures
```

`bun run build` leaves the files in `dist`, and the next `cargo build` puts them in the program.

## A screen

**Where it lives.** One folder for each area, with an `area.ts` that exports `area`: its address, its place in the bar, what a person must be allowed, its screen, the things that open beside a list (by kind), and what can be done there (`jobs`, which Home and the line at the top offer). Nothing else lists it. Screens and things are loaded when they are opened, so `area.ts` imports no part. `src/groups` is the example, and `src/people`, `src/apps` and `src/audit` have the thing without its list.

**What it is made of.** `Page` around the list; `Thing` and `Section` for what is beside it; `Handle` for the name of anything, which opens it; `Lines` for a short list in a thing. `show("group.<id>")` of `useOpen` opens something, and stands in the address.

**How it loads.** `useRead(path, params, query)` for one thing, `useList(path, params, query)` for a list with `more`. Both give a `Load`, which every part takes, so loading, empty and failed are the parts' work. Paths, fields and answers have the types of `src/api/schema.ts`, made from `docs/api/openapi.json` by `HALLKEEP_WRITE=1 scripts/test-api-types`.

**What a person may do.** `useOrganization().may("manage_groups")`. What they may not do is not shown. An area and a thing name what they need, and say so to someone who opens them by address.

**How it saves.**

- _Something that is there:_ `useSaving` with the fields by their names in the API, and a `SavingForm` around `Field {...saving.field("title")}`. It sends what was changed and nothing else, with the version when there is one, and shows both values when somebody else changed the same field. `src/apps/App.tsx` is the example. `NotShown` names the settings that the page has no place for.
- _Something new:_ `useAdding`, with the same form (`src/groups/AddGroup.tsx`).
- _One press:_ an `Act` on a button, a `Line` or a `Confirm`: call `useApi()`, then `readAgain()`, which reads again all that is on screen (`src/groups/Group.tsx`).

What is filled in is kept in the tab until it is saved, so a session that ends loses nothing. **Never put a secret in such a form.** Give a thing's form a `name` with its id in it.

**How it shows errors.** Throw nothing and catch nothing: every part that acts or loads shows the API's problem with its fix, at the field that it names when the form has a `Field` of that name. The end of a session is seen to by the frame.

**How it is tested.** What can be wrong without a browser, in a `*.test.ts` beside it. The rest in `tests/browser/console-<area>.spec.ts` against the real program: `northwind()` in `console.ts` there fills an organization, and `ask()` calls the API. Add the screen to the list of pictures in `console.spec.ts`, which also holds it to WCAG AA and to 360 px. Then look at them.

## Rules

- Nothing on screen that the API did not say, and nothing about what is still to come.
- Words are in `<Part>.words.ts` beside the part, never in it. Those of the audit log's sentences are in `src/log`.
- The accent means "this waits for you" and nothing else.
- The page's policy allows no inline script or style: no `<style>`, and no library that makes one.
- `src/styles/tokens.css` and `fonts.css` are the sign-in pages' too, so they import nothing.
- React Aria comes with English only (`vite.config.ts`). A second language brings its file back there.
- The kit with React stays under 150 KB compressed (`bun run size`), the first load under 200 (`console.spec.ts`).
