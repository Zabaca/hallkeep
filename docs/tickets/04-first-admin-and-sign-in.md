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
