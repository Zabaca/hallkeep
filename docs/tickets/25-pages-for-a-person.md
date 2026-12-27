# 25. The pages everyone sees, and a person's own

**Outcome:** signing in is one touch for most people, and everyone can look after their own way in without asking anybody.

**Read:** `docs/design.md`, results of 04, 12, 13 and 11.

**Owns:** `crates/signin/templates`, its styles, the page for a person's own account. All HTML from the server, no script but the passkey's (ADR 0008).

## Build

- The pages of 11, 12 and 13 in the chosen look and in one voice: another way to sign in, password, second step and its setup, codes, recovery, invitation, signing out, choosing an organization, no access, each error of 06.
- **My apps** with links and pictures; **my ways in** (passkeys with names and when last used, password, second step, recovery codes); **where I am signed in**, with a way to end each. A place on the page of no access, and on **my apps**, for asking for access: what is behind it is 25b.
- What a page asks is said before what it is for: one thing on a page, one button in colour.
- An address is never lost between steps, password managers and code filling work (`autocomplete`), and going back does no harm.
- A name typed at `/passkeys/new` is lost when the sign-in is too old by then and they have to sign in first. It comes back with them.

## Not here

- **25b, asking for access:** its table, walls, limits, letter and what admins see on Home. Built beside this one, by another; the two meet in one form with one button.
- The pages that 17 brings (saying yes to an agent, connecting one) get the look when 17 is on main.

## Done when

Every page passes at 360 and 1440 px, light and dark, by keyboard, with axe and with script off (passkeys apart). A list in the result names each page with its picture for the lead's look.

## Result

Built 2026-12-26. Every page a person meets has the look of design C, sent as HTML, with the passkey's script and no other.

**What a person meets now**

- Signing in is one button. "Another way" opens the rest.
- **My apps** opens each app with its whole row. Where Hallkeep knows no address of one, it says "Open it where you always do". Apps have a letter until they have pictures (43).
- **How you sign in** lists passkeys, password, second step, email and, last, **where you are signed in**: each session with how and when it began and the apps opened from it, "Sign out there" for each, and "Sign out everywhere else". A bar leads between this and My apps.
- Changing something stands in the open; removing it opens on demand, with what it costs said beside the button.
- A name typed for a passkey comes back after the sign-in that it needs. An address typed with a password that did not work goes along to "I cannot get in", and one a code was asked for goes along to "ask for another code".
- The page of no access and My apps include `asking.html`, which 25b fills.

**Decided here**

- *The list of sessions* stops at 30 and keeps no name of a browser or machine. An id that is somebody else's, or no id, shows the page again without a word. "Sign out everywhere else" also ends recovery links and second steps that were begun. It is one new read in `core` and `store`, with no migration.
- *What was typed* is kept in a cookie of that browser, `hk_typed`, for 15 minutes: for the person alone (a passkey's name), or for the code or the browser (an address). It is in no address and no log (R30).
- *A name is kept when the button is pressed,* not when the sign-in grows old while the browser's own passkey window is open: there the page says to sign in again, as before.

**How it was tried**

| What | Outcome |
|---|---|
| Rust tests of the workspace, with those that measure waiting | pass |
| Pages in a browser, sign-in and console | pass |
| axe, no sideways scrolling, and every control reached by Tab with its focus seen, at 360 and 1440 px, light and dark | setup, sign-in, the other ways in, invitations, the way to an app |
| The walk of those other ways in with JavaScript off | passes, but for the button that makes a passkey in recovery |
| `cargo deny` | pass |

**Pictures**

`PICTURES=FOLDER scripts/test-browser pictures.spec.ts` takes each of these at 360 and 1440 px, light and dark, as `NAME-WIDTH-THEME.png`.

| Pages | Names |
|---|---|
| Before anyone is there | `not-set-up`, `setup`, `setup-mistake` |
| Signing in | `sign-in`, `sign-in-another-way`, `sign-in-for-app`, `sign-in-trouble`, `sign-in-again`, `password`, `password-mistake`, `ask-code`, `code-mistake`, `second-step`, `second-step-mistake` |
| My apps | `apps`, `apps-none`, `apps-keyboard`, `came-back` |
| How you sign in | `ways-in`, `ways-in-all`, `ways-in-two-places`, `signed-in-places`, `address-code`, `passkey-new`, `set-password`, `set-password-mistake`, `set-second-step`, `set-second-step-mistake`, `recovery-codes`, `recovery-codes-again` |
| Getting back in | `ask-recovery`, `recovery-asked`, `recover`, `recover-mistake`, `recover-chosen`, `recover-opens`, `recover-password`, `recover-second-step`, `recover-over` |
| Invitation | `invitation`, `invitation-by-hand`, `invitation-left`, `invitation-left-new`, `join`, `join-ticked`, `join-stops`, `join-stops-all`, `join-password`, `join-password-mistake` |
| On the way to an app | `choose`, `no-access`, `app-off`, `app-unknown`, `app-address-wrong`, `request-over`, `trial` |
| Signing out | `sign-out`, `signed-out`, `sign-out-from-app`, `signed-out-from-app`, `sign-out-wrong`, `no-page` |

**Left, and weak**

- No picture of no access where an app asks for a second step or another kind of sign-in, of the pages of an installation that sends no mail, or of "try again later".
- No test asks a screen reader, and no person has walked the pages on a phone.
- After "Back to signing in" from the page that says a letter is on its way, and on any page reached by another road than those above, the address is typed again: the browser offers it (`autocomplete`).

