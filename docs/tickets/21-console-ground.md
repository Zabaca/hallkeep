# 21. The console's ground: client, signing in, one program

**Outcome:** the owner signs in at the public address and lands in a real console, served by the one program, with nothing made up on screen.

**Read:** ADRs 0003, 0005, 0008; `docs/design.md`; results of 05 and 21a.

**Owns:** `console/src` apart from the kit's parts, `crates/console`, the build steps in the image. Tickets 22 to 24 build on it at once, so it settles where a screen lives, how it loads and how it saves.

## Build

- **Client** made from `docs/api/openapi.json` by a generator that adds no code to the shipped bundle beyond a thin fetch; made again in CI and compared. If the description cannot be read by it, the description is wrong: put it right.
- **Signing in** is the server's own sign-in page and its session cookie. When the session ends in the middle of a form, the person signs in and finds the form as they left it.
- **Built into the program:** hashed files, compressed, cached for ever, the page itself never. A content security policy with no inline script. A plain `cargo build` says that the console is not included. Not found inside `/console` is the console's own page.
- **The frame:** the router, the bar, the list with the thing beside it, the one line that finds people, apps, groups and entries through the API, the organization's name (and a way to switch only when there are two), who I am.
- **One way to save:** `PATCH` with the fields that changed and `If-Match`; if someone changed it meanwhile, both are shown. Every error from the API is shown with its fix, at the field it names. A form that does not know a setting says that it is set and never sends it.
- **Home:** what waits for a yes, what happened, nothing else.
- Loading, empty, failed and "you may not" for every list, once, as parts.

## Done when

Browser tests against the real program: from an empty database to Home; a session that ends in a form; two people changing one thing. The first load is at most 200 KB gzip without typefaces. No screen has data that does not come from the API.

## Result

`/console` is served by the program. The owner sets Hallkeep up, or signs in, and lands on Home: what happened, from the audit log, with every name in it a way to the thing. Groups are the whole example: a list, a group beside it, putting people in and taking them out, adding one, removing one after being told what is lost. A person, an app and a log entry open beside any page, from any name and from the line at the top. How to build a screen is in [`console/README.md`](../../console/README.md).

**Measured.** First load of Home in the real program: 130 KB gzip of the 200 allowed, and 52 KB of typefaces. A person among 5,000 is found 0.3 s after the first key, typing included; the query takes 5 ms. `bun run check`: 120 browser tests of the parts. `scripts/test-browser`: 47 of the console against the real program, with axe (WCAG 2.2 AA) and sideways scroll on every page at 360 and 1440 px, light and dark.

**For ticket 07's image.** Before `cargo build`: a stage with bun of the version in `console/package.json` that runs `bun install --frozen-lockfile && bun run build` in `console/`, and its `console/dist` copied to `/console/dist` of the source. `HALLKEEP_CONSOLE=required` for the build, so that an image without the console is an error. `.dockerignore` must let `console/` in, without `node_modules` and `dist`.

**Decided here.**

- An address is `/console/<organization>/<area>?open=<kind>.<id>`. An area is a folder with an `area.ts`; nothing else lists it. What the line at the top looks through, the log's sentences and the fixes of an area are in it too, and its browser tests are in a file of its own, so 22 to 24 share only what the README names. An area without a screen is in no menu: Apps, People and the audit log appear with their tickets.
- After signing in, setting up and recovery everyone goes to `/`, which sends whoever looks after something to the console and everyone else to their apps. That page has a link to the console for them.
- A change shows what its answer said at once, and the rest of the page is read again behind it. When that fails, a line under the bar says that the page may be out of date, and stays in sight.
- When the answer to a change is lost, the console says that it may have been done and looks. Adding goes with an `Idempotency-Key` that is kept with the draft, so trying again gives what was made. Its secret is not given twice, so another one is offered. The same when the form was closed before the answer came.
- While a secret is on screen that nobody has said they saved, everything that would close it asks first: a link in the console, Escape, the way back and the browser's back. `lib/holding.ts` does it for whatever changes the address.
- The console asks to sign in by `/console/_sign-in?to=`, which takes only a page of the console. The way back is kept as a request of this browser, as for an app and with the same limits: ten for a browser, 20,000 in all, and a cookie for each while the browser has none.
- A form keeps what was changed in the browser's tab, by person and organization, until it is saved. Someone else in the same tab gets none of it.
- When somebody else changed other fields, both changes stay and nobody is asked. When it was the same field, nothing is sent until one is chosen. What is changed while the rest is being saved stays in the form, and is not sent before Save is pressed again. Every `PATCH` route has to have a version: without one the console sends nothing.
- The API's lists of people, groups and apps take `search` (every word, anywhere in the name or address), and the audit log takes `reference`.
- The types in `console/src/api/schema.ts` are kept in the repository, made by openapi-typescript in `tests/api-types`, and compared there in CI. The fetch around them is ours. No new dependency is shipped.
- An audit sentence is made from the entry's details, so that its names can be pressed. A kind that the console does not know shows the API's own sentence.
- React Aria would put a `<style>` in the page, which the policy refuses. `index.html` and `base.css` take its place.

**Touched outside.** `core` and `store`: a `search` and a `reference` in the filters of lists, no migration. `api`: the two parameters. `signin`: where one lands after signing in. `tests/browser`: the same, and the console's tests. `scripts/test-browser` builds the console first. The kit: a form shows several faults at their fields, a tick's note goes under it on a phone, `Beside` takes what stands there while nothing is open.

**Left, and weak.**

- What waits for a yes comes with ticket 17. `Home.tsx` says where it goes.
- A list is read whole up to 200, then by "Show what came before"; the title counts only when all are there.
- The steps that keep a waiting request, with its cookie and its limits, stand in `oidc` for an app and in `console` for the way back. Both use the same parts of `store` and `keys`. A third that needs them is the time to put them in one place.
- When 20,000 requests wait already, whoever signs in from the console begins at its first page and not where they were. How many a network may begin comes with ticket 10.
- Save pressed in the same instant as coming back to a tab where someone else has signed in meanwhile still saves as the new person: `/me` is on its way then.
- Two organizations are tested with a made-up second one in the browser, because nothing makes a second one yet.
- Chromium only. On an iPhone, React Aria's stop on scrolling behind a dialog is refused by the policy, so the page behind may scroll. Not checked on one.
