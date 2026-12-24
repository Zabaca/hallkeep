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
