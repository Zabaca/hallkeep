# 04. The first admin, a passkey, and the sign-in pages

**Outcome:** someone starts Hallkeep against an empty Postgres, opens a link, makes a passkey, and is signed in as the owner of their organization.

**Read:** ADRs 0007, 0008; `docs/research/console-and-pages.md` sections 2 and 4.

**Owns:** `crates/signin`, its queries in `crates/store`, migration `0003` (setup links, the state between a passkey's two steps, pending requests), `crates/hallkeep`; refusals R8, R9, R13, R14, R24.

## Build

- **Starting:** `hallkeep serve`, configured by variables or flags (database, key ring, address to listen on, public address), each also readable from a file. When something is missing it says all that is missing at once, and how to set it. `/healthz` and `/readyz`. Clean shutdown. A time limit on every request, which also ends a query on a connection that hangs. Logs readable by people, JSON on request.
- **Setup:** with an empty database, `serve` prints a one-time setup link (from the public address given), good for an hour, hashed in the database, printed again on restart if unused. The page asks for the organization's name, a name, an address and a passkey. It says plainly that the public address is permanent. It stores the issuer and passkey domain. Afterwards the setup page does not exist. `hallkeep setup-link` prints a new link while no owner exists; `hallkeep recover-owner` makes a sign-in link for an existing owner from the machine itself, and writes it in the audit log.
- **Passkeys** with `webauthn-rs`: add, sign in (with the browser's own passkey picker, no address needed first), user verification required. The state between the two steps is in the database, for one use, for five minutes, tied to the browser.
- **Pages:** askama templates, no script but the passkey file, strict content security policy, no framing, `Referrer-Policy`, no caching. They work at 360 px, in dark mode, with a keyboard, and with a screen reader (labels, focus, errors tied to fields). Look: `docs/design.md`, with the sign-in, "another way", no access and my apps screens of design C (`git show origin/20-design-c:design/c/...`) as the reference; colours, type and spacing come from the console's own `console/src/styles/tokens.css` and `fonts.css`, included at build time, so there is one file (ADR 0008). An organization's own colour on these pages waits for ticket 43.
- **Cookies:** `__Host-` prefix, `Secure`, `HttpOnly`, `SameSite=Lax`. Plain `http://localhost` works for trying it out. Forms are protected from other sites by checking `Origin` and `Sec-Fetch-Site`, and by a token.
- After sign-in: a page of the apps the person can open, and sign out. Sign-in carries a pending request (an app's, later) through all its steps, kept in the database and not in the address.
- Error pages with a reference number that finds the audit entry.

## Done when

A browser test (Playwright with its virtual passkey, in `tests/browser`, run by `bun` or `npm`, in CI) goes from an empty database to signed in, signs out and in again. The refusal rows are tested against the API directly. With hostile `Host` and `X-Forwarded-Host` headers every link still shows the stored issuer.

## Result

Built 2026-12-24. `hallkeep serve` answers on its address, with setup, passkeys, sign-in, sign-out, the apps page and the no access page; `hallkeep setup-link` and `hallkeep recover-owner`. Migration `0003`. How to try it is in the README.

**For the tickets that build on it**

| Ticket | What it needs to know |
|---|---|
| 05 | An app has no launch address yet, so the apps page names the apps and links to none |
| 06 | To send someone to sign in: `SignIns::keep_request` with a path to come back to, then `/sign-in?request=<id>`. They return to that path with the same id. When the decision refuses, send them to `/no-access?request=<id>`, which decides again itself and writes the refusal down. The request stays until its hour is over, so whoever issues a code has to make it count once |
| 06, 07, 13 | The owner's email address is stored as typed and not verified. Nothing may match on it or hand it to an app as verified |
| 07 | The program speaks `http` and expects a proxy in front for `https`. The proxy needs no special headers |
| 25 | Someone whose organization wants more than a passkey is sent to sign in again when they add one, and nothing asks for the missing proof yet. A passkey can be added, not listed or removed. After a recovery the old passkeys go on working, and the page says so |

**Checked**

| | |
|---|---|
| Tests | 33 in `core`, 59 in `keys`, 11 in `signin`, 120 in `store`, 56 in `hallkeep`. `scripts/check` is clean on Postgres 18 |
| In Chromium, with its virtual passkey | 9 tests in `tests/browser`: empty database to signed in, out and in again; setup by keyboard alone; recovery; a second passkey; and every page at 360 and 1440 px, light and dark, with no fault found by axe, no sideways scrolling and nothing stopped by the content security policy |
| By eye | Pictures of 11 pages in those four forms (`bun run shots` in `tests/browser`), beside the design |
| By hand | Missing and wrong settings are listed together. `serve` on an empty database prints its link, answers the health addresses and stops on SIGTERM. It held 18.6 MB after a few pages (debug build, arm64 Mac, one reading) |
| Lines broken on purpose | `scripts/mutants` found six that no test noticed in `signin`. They have tests now, or are gone because they did nothing |
| Not checked | A real phone or security key, Safari and Firefox, a real screen reader, a proxy in front |

**Decided here**

- *A request's id is in the address, its contents are not.* The id is worth nothing without the browser's own cookie (ADR 0008).
- *Adding a passkey* takes the `FullySignedIn` of ticket 03, not older than 15 minutes, and the store looks again whether that session is still good.
- *The first owner's role* is given by setup itself and not through an `Acting`, since nobody is there yet who could give it and only the program at the machine may act as the operator. The log names the operator, whose link it was.
- *The apps page* shows a session that came through an organization's outside login that organization and its apps, and nothing of others.
- *The setup link goes to standard output and not to the log,* since logs are often sent elsewhere. An earlier link stays good for its hour, because another copy may have shown it.
- *`serve` does not start with another public address than the stored one,* and says which it is.
- *A person and a passkey nobody knows* get the same answer, after the same work: the signature is checked against a key that nobody has.
- *Time limits:* 20 seconds for a request, 15 for a query, after which the database ends it, and 2 for a pooled connection to show that it still answers.
- *On `http://localhost`* the cookies have neither the `__Host-` prefix nor `Secure`, which not every browser takes there.

**Changed outside this ticket's files**

- `core`: the `SignIns` trait and its types, two ids, four kinds of audit event, `Session::tells_of`. `signin` may not use `store`, so what it asks for has to be there.
- `keys`: two kinds of token, the form token, reference numbers, and the cookies' names and attributes.
- `scripts/check` and CI run the browser tests. The mutants of a pull request run to the end when one part fails, so that one run names them all. CI now also runs for the three places in `console/` that the pages include.

**Left**

- No limit on tries (R25). Each refused passkey writes an audit entry, and anyone can cause them. So does each view of the no access page.
- Someone who reads an answer very slowly holds a connection; only requests have a time limit.
- "Ask for access" from the design is not built, since nothing receives it yet.

## Changed after review

- **A passkey nobody knows was refused quicker than a known one,** when it was of the kind that is copied between devices, as those of phones are: 3 ms against 5. The library compares that before the signature. Now the stand-in is of the kind the answer says, and a known passkey that says it is of the other kind is held against the stand-in too, since it would have been the quicker one. A test looks at how far the check goes, because the clock alone missed this.
- The test of 20 setups at once now fails without the lock it is there for.
- Using a recovery link ends the person's other ones.
- An address that names two requests asks for none, where it was a plain 400.
- The README says that a container's logs usually hold the setup link.
- The test that nobody can tell whether a passkey is known goes by the log and no longer by the clock: each refusal, of both kinds of passkey, has to come from the check of the signature.
- **What a stranger sent could reach the log,** because the library names some faults with it. Only the name of a fault is logged.
- With the database away or busy, pages answer 503 and say so (`database_unavailable`, `database_busy`). They wait three seconds for it, where the rest of Hallkeep waits ten.
- `serve` stops at once when told to while it starts, however long the database takes to answer.
- An address that cannot be read, such as `/setup/%FF`, gets our own page.
- A database that refuses the role or the password says that (`database_login_refused`), and not that it may not be running.
