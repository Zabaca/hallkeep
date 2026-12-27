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
