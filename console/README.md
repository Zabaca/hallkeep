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

**Where it lives.** One folder for each area, with an `area.ts` that exports `area` (`src/app/area.ts` says what is in it): its address and place in the bar, its screen, the things that open beside a list by their kind, what can be done there (`jobs`), what the line at the top looks through (`finds`), its sentences of the audit log (`told`, `settings`) and what to do about its problems (`fixes`). An organization that is an app's customer shows its admin only the areas that say `customer`, with `in <app>` under its name; the others keep their addresses. Nothing else lists an area. Screens and things are loaded when they are opened, so `area.ts` imports no part. `src/groups` is the example; `people`, `apps` and `audit` have a thing without its list, and `agents` only its words.

**What it is made of.** `Page` around the list, with `PageHead`, `RuledList` (or `DataTable`) and `More` under it. `Thing` and `Section` for what is beside it, `Lines` for a short list in there, `Handle` for the name of anything, which opens it. `show("group.<id>")` of `useOpen` opens something, and stands in the address.

**How it loads.** `useRead(path, params, query)` for one thing, `useList(path, params, query)` for a list, whose `more` goes to `More`. Both give a `Load`, which every part takes, so loading, empty and failed are the parts' work. Paths, fields and answers have the types of `src/api/schema.ts`, made from `docs/api/openapi.json` by `HALLKEEP_WRITE=1 scripts/test-api-types`.

**What a person may do.** `useOrganization().may(...)` with `read`, `read_audit_log`, `change_organization`, `manage_people`, `manage_groups`, `manage_apps`, `manage_access` or `manage_agents`. What they may not do is not shown. An area and a thing name what they need, and say so to someone who opens them by address.

**How it saves.**

- _Something that is there:_ `useSaving`, and a `SavingForm` around `Field {...saving.field("title")}`, with the fields by their names in the API (`src/apps/App.tsx`). It sends what was changed and nothing else, held to the version, and shows both values when somebody else changed the same field. **Every new `PATCH` route comes with a version** (`ETag`, `If-Match`) and answers with the thing as it is then: without a version nothing is sent. `NotShown` names the settings that the page has no place for.
- _Something new:_ `useAdding`, with the same form (`src/groups/AddGroup.tsx`). Send its `once` with the request, so that nothing is made twice when an answer is lost.
- _Something new with a secret:_ give `useAdding` a `secret`: what it is called, where it is in the answer, and how to get another (`another`). **`another` must also end the lost one:** an app's new secret takes the place of the old one, a new key does not, and two working keys would be left. The form then shows it once in a `SecretOnce`, or says that it is lost and offers another. `src/kit-page/Adding.tsx` is the example.
- _One press:_ an `Act` on a button, a `Line` or a `Confirm`: ask `useApi()`, show what came of it with `useInLists()`, and call `readAgain()` without waiting for it (`src/groups/Group.tsx`). When reading again fails, the frame says so.
- _What cannot be taken back, in something that comes up under a press:_ a `MeantButton`. The second press of a double click lands on it before anybody has read. Every button of the dialogs of `Confirm`, `SecretOnce` and the frame has it. The way out has `isWayOut`: it holds off only the pointer and a key that is held down. A browser test waits by `click()`, and before a key, on any but the way out, by `toBeEnabled()`.
- _A button in each line of a list:_ `Lines` with `Line`, or a `RestingList` around lines of your own with a `Button` in each. When a line goes, the next one comes to lie under the pointer, and a second press would take that too. So once a line has come, gone, moved or grown, the buttons in it take only a press that began half a second later, and the focus goes to the line and not to its button. A test waits as for a `MeantButton`.

What is filled in is kept in the tab until it is saved, so a session that ends loses nothing. **Never put a secret in a field.** Give a thing's form a `name` with its id in it.

**Nothing is changed in another's name.** Somebody else can sign in from another tab, so `api/client.ts` asks who is signed in before every change (`session/who.ts`) and sends nothing for another person, nor where `/me` no longer names anybody; the page stays, a read that is refused to them takes nothing off it, and nothing that is off the screen is shown to them from memory (`api/read.ts`), until whoever is there says what to do. Signing in leaves the page, so a dialog says what to copy first. A change is two requests of the 100 at once for that reason. A list that is sent one line at a time stops at `somebody_else` and `not_sent`, as `people/Add.tsx` does.

**What is shown once** is a `SecretOnce`, and `styles/shared.css` never hides it, or what holds it, behind something that is still loading. One that is kept in memory until it is saved is forgotten once they go on without it (`whenLeft` in `lib/holding.ts`). It is kept only for who made it: once somebody else is there, what is not on the screen is forgotten (`useOnScreen` in `apps/made.ts`). A key or a link whose answer comes once somebody else is there is not taken in, and whoever asked reads that nobody saw it once they are back (`save/unseen.ts`): pass such an answer through `useForMaker`.

**How it shows errors.** Throw nothing and catch nothing: every part that acts or loads shows the API's problem with its fix, at the field that it names when the form has a `Field` of that name. The end of a session is seen to by the frame.

**How it is tested.** What can be wrong without a browser, in a `*.test.ts` beside it. The rest in `tests/browser/console-<area>.spec.ts` against the real program: `northwind()` in `console.ts` there fills an organization, `ask()` calls the API, and `pictures()` looks at each page at both widths, light and dark, and holds it to WCAG AA. Then look at them yourself.

**What areas share.** `northwind()` in `tests/browser/console.ts`, the parts, and `schema.ts`, which is made again and never merged by hand. Everything else about an area is in its own folder and its own test file.

## Rules

- Nothing on screen that the API did not say, and nothing about what is still to come.
- Words are in `<Part>.words.ts` beside the part, never in it. Those of the audit log's sentences are in `src/log`.
- The accent means "this waits for you" and nothing else.
- The page's policy allows no inline script or style: no `<style>`, and no library that makes one.
- `src/styles/tokens.css` and `fonts.css` are the sign-in pages' too, so they import nothing.
- React Aria comes with English only (`vite.config.ts`). A second language brings its file back there.
- The kit with React stays under 150 KB compressed (`bun run size`), the first load under 200 (`console.spec.ts`).
