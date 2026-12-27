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

## Result of 33a

Built 2026-12-27: `crates/scim`, with nothing that calls it yet. The crate's own page (`src/lib.rs`) says in what order it is used.

**What the rest of 33 has to know**

| | |
|---|---|
| **A step that waits for a person** | `Step::is_new_to_us` is true when nothing but an address leads to the account, and `Step::foreign_id` gives the id that it has from somewhere else. The crate does nothing about either. A match that asks for no change is one too: to keep its id is to take the account over |
| **The app's id** | `take` gives back the account. Keep its id with the membership (`Person::account`): from then on the account is known by it, whatever happens to addresses, and it is the only way for an app that does not keep our id |
| **Which address** | `Profile::address` is only what `Tx<AsPerson>::profile(owner, Some(through))` gives (`crates/store/src/oidc.rs`), never `person_emails` or `memberships.address` read for it: an admin could write one address after the other and learn from the app which of them the person has shown elsewhere. The branch `written-addresses` adds that the person has to have said that it is theirs |
| **Nobody without an address is closed for it** | When that gives none, the person is neither `Have` nor `HaveNone`, which would close what they have. Leave them out and say so on the page, since an account that they have then stands among those not known here. When they say later that the address is theirs (`Tx::say_theirs` on that branch, which queues nothing), a job has to begin |
| Whoever leaves | is closed only by the app's id or ours. For an app that keeps no id of ours, a membership without the app's id closes nothing, so its preview has to be done first |
| `look_up` knows one person | Whether two people here have one address only the preview says. Before a job makes or changes an account, ask our own tables for that |
| Still different afterwards | An app that writes a name in its own way takes a change and shows the same difference again. `take` gives the account as it is, so a job must not go on until there is none |
| `Different` | Somebody changed something in between. For a preview: a new one. For a job: look up once more |
| Two at once | One person's jobs run in order, as this ticket says. Two that make the same person at the same moment could both find nothing |
| A preview | is as large as the app's list, up to 20,000 accounts. `Listing` is not kept anywhere; one that stopped goes on only in the same program |

**What `Outgoing` needs** (`crates/hallkeep/src/outgoing.rs`), so that it can be a `Sends`

- GET, POST, PUT, PATCH and DELETE. The headers `Authorization` (`Request::authorization`, a secret), `Accept` and `Content-Type` from `Request::media_type`.
- The answer's number, its `Retry-After`, and its body, also of an answer that is no yes. Up to `LONGEST_ANSWER` (1 MiB), where it reads 256 KiB today and keeps nothing; more is `NotSent::TooMuch`.
- An address that may not be asked is `NotSent::Address`; everything else that goes wrong is `NotSent::NoAnswer`, also when the request may have got there. A redirect is given back and not followed, as today.
- It sends nothing a second time by itself.

**Decided here**

- **Accounts only.** `Ways::groups` is there, and nothing reads it yet: groups are 33's.
- **`externalId` is the membership's id.** One from somewhere else is replaced and shown as a difference first.
- **Two addresses are the same** by `core`'s rule and without regard to capitals. What is no address is nobody's.
- **What an app does not show is counted** (`Preview::unread`), since whoever is missing from its list looks as if they had no account.
- **An app that says yes and leaves the account open** is `StillOpen`: after closing, the account has to read closed or be gone.
- **Other addresses of a person stay.** The main one is replaced; PUT sends back all that the app had.
- **No filter with more than one condition, for any app,** so there is no setting for it. Where an app cannot find by address or by our id, its whole list is read.
- **What an app writes in an error is not kept,** apart from the one word `uniqueness`.
- **Names in two:** `Profile` has room for both parts. Without them the last word is taken for the family's, which a preview shows.

**Measured:** the same cases against nine stand-ins and against `scim2-server` 0.11.0 in six ways of asking it, the latter in 36 seconds. Each of making, changing, closing and deleting is stopped after every request, in five ways, and tried again: never a second account. 334 mutants of the crate: 284 caught, 47 do not build, 3 missed, which have tests now. The fuzzer `scim_answers` ran seven minutes, 6.5 million inputs. Before that it found that the id of an account, which can be an address, was in the `Debug` of a request; only the host is now.

**Not checked**

- **A real app.** What Slack and GitHub do is taken from their papers of 2026-12-27, and what a real one does differently cannot be known here. Before an app template says that provisioning works, somebody connects that app once.
- Slack's `userName` has at most 21 letters. That it makes one out of an address is what its papers say; the stand-in does it that way.
- Somebody who changes the account in the app between our last look and our change is overwritten in the same fields, and by PUT in all. `ETag` is not used.
