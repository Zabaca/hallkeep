# 33. Provisioning: apps that make and close their own accounts

**Outcome:** giving someone access makes their account in the app, and taking it away closes it, without anyone's existing account being touched by surprise.

**Read:** RFC 7643 and 7644; `docs/research/proving-it.md` section 3; 11's jobs.

**Owns:** `crates/scim`, its modules in `store`, `api` and `console`.

## Build

- **Look up, preview, then act.** The first connection reads what the app has and shows: matched by address, to be made, there but not known here. Nothing is sent before a person or an approved agent says yes. What is not known here is never changed or closed, only listed.
- **After that** each change of access, name, address or group is a job; one person's jobs run in order; tried again with growing delays and as long as the app says to wait; after a day it is given up, shown on Home, and can be run again.
- **A match by address alone, after the first yes, waits for a person** (from the shape of 33a): one that came into the app after the preview, or that another system looks after, would else be taken over by a job that nobody looked at. Everything known by the app's id or by ours goes on by itself.
- **Closing** is `active: false`. Nothing is ever deleted unless the app's settings say so, by name and with a warning.
- **How apps differ is data,** not branches in the code: `externalId` needed, PUT erases what is left out, no groups, one filter for each request, no deletion.
- **Every night** the app's list is compared with ours and differences are shown; they are not put right by themselves unless that is switched on.
- The token is sealed, tested before it is saved, and never shown again.

## Done when

The same set of cases runs against a strict server written by others and against stand-ins that behave as Slack, GitHub and an app that breaks half way. A program stopped at any point of a job leaves no second account (tested by stopping it at each). A preview that is out of date is refused.

## 33a, ahead of 31: the protocol alone

**Outcome:** `crates/scim` can look up, preview, make, change and close accounts in an app over SCIM 2.0, proven against a strict server of others and against stand-ins of what real apps do. Nothing in Hallkeep uses it yet, as with 32a.

**Owns:** `crates/scim`, `scripts/test-scim`, its job in CI. No table, no route, no page.

- **Pure where it can be.** What the app has and what should be there go in, a preview comes out: *matched* by address, *to be made*, *to be changed* (which fields, from what to what), *to be closed*, *there and not known here*. The last is never touched. Two accounts there with one address, or one there that two people here would match, are said and stop those people alone.
- **A preview has a print** of what it was worked out from. Acting on it reads what it changes once more, and stops for whoever is different by then.
- **How an app differs is data** (`Ways`): `externalId` needed, PUT erases what is left out or PATCH is taken, no groups, one filter for each request, whether a closed account still holds its address, what "closed" is. No app's name in the code. The data has room in the app templates (35), whose schema is not changed yet.
- **Closing is `active: false`.** Deleting is a way of its own that somebody must have named, never what a failure falls back to.
- **Stopped at any point leaves no second account:** look up before making, by `externalId` first and by address after; an answer that was lost is looked up and not sent again. Shown by stopping it after each request.
- **Said back in kinds, not in the app's words:** wait this long (`Retry-After`), try again, it will never work and what to do, the token is refused. What an app sends is cut and cleaned before it is kept, and the token is in no error, log or `Debug`.
- **Sending is a trait.** The program's one client for what goes out (`crates/hallkeep/src/outgoing.rs`) fits it; the crate opens no connection itself.
- Sizes and pages of a list have limits, and an app that never ends its list is stopped.

**Done when** the same cases run against `scim2-server` (pinned, in a container) and stand-ins that behave as `docs/research/proving-it.md` section 3 says of Slack and GitHub, and one that breaks half way; the reading of answers is fuzzed as `saml`'s is; `cargo deny` passes. What a real app does differently from its papers cannot be known here, and the Result says so.
