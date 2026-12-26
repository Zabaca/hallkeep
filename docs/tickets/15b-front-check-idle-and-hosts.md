# 15b. The front check keeps an organization's idle limit, and a host belongs to who has it

**Outcome:** someone whom the organization's rules would send to sign in again is not let into an app behind a front check, and nobody can keep an organization from guarding its own host.

**Needs:** 15, 10b, 14.

**Read:** ADR 0007 (what it says of being away), the Result of 15, `store/src/sessions.rs`.

**Owns:** `crates/front-check`; `front_check.rs` in `core`, `store`, `api` and `cli`; `docs/front-check`; ADR 0007 as far as it speaks of this.

## Build

- **The idle limit.** With `idle_minutes: 15` and five hours away, Hallkeep sends the browser to sign in, and the app answers 200 (shown in the review of 15). ADR 0007 says that being away cannot be told at an app, but here every request is seen. Count it, without a write for each request: noting that someone is there once a minute is enough, and it skips a row that is held (05b). A person at work in such an app counts as there at Hallkeep too, or say in the ADR why not. The strictest limit among the organizations whose rules hold for the app decides.
- **Whose host.** Whoever registers a host first keeps it, so organization B can keep A from guarding its own name (`host_taken`). Choose the simplest thing that is safe: the operator frees a host by command, and the error says so without saying who has it. Proof by a DNS record comes with 45, if a customer needs it.

- **An app's redirect addresses and its front check.** Whoever replaces the list of redirect addresses can drop the front check's own address, and then nobody can sign in at that app, without a word (14 and 15 both saw it). The front check's address is not in that list for people to keep: it belongs to the front check, stays as long as that does, and is shown beside the list.

## Done when

The five hours from above end in a sign-in and not in the app, over two copies of the program. A thousand requests of one person in a minute cost one write. The operator takes a host from one organization and the other registers it, and the old one's key opens nothing.

## Result

Built 2026-12-25. Whoever was away for longer than the rules allow signs in again before an app behind a front check opens. A host can be freed on the server for the organization it belongs to. The front check's address can no longer be lost. Migration `0017`.

**For the tickets that build on it**

| Ticket | What it needs to know |
|---|---|
| Any that lets people on where each request is seen | Ask with `decide_while_there`, and note the person with `note_there` only after they were let through. `decide_again` stays for apps that renew on their own |
| 16 | `oidc.redirect_addresses` holds what people wrote and never the front check's address, which is refused there. `front_check_address` is shown beside it and cannot be set. The list may be left out of a new app |
| 22 | `oidc.front_check_address` and the note `no_redirect_address` have no place on the app's page yet, as the other addresses have none |
| 45 | A host that was freed is anyone's until someone registers it. Proof by DNS would close that gap |

**Measured**

| | |
|---|---|
| A thousand requests of one person, 50 at once, over two copies of the program | One write in the whole database, but for the program's own jobs and keys |
| 100 that all saw the same last sign of someone, over two stores | One write, and none waits for a session that something else holds |
| A strict organization (15 minutes) and a patient one, whose app is asked every 10 minutes for five hours as each of the four proxies asks | The strict one's app answers 401 from 20 minutes on, the patient one's 200 |
| 100 requests while nothing can be noted | All answered at once, and access that ended meanwhile closes the app |
| What the store takes to answer one request, asked in turns in one process: before this ticket, with one time for the whole session, and as it is now with one for each organization (medians of 1,500, two runs, load 40 to 50) | One at a time 6.0 and 6.1 ms, then 7.1 and 7.2, now 6.7 and 6.8. Four at once 4.9 and 7.1 ms, then 5.6 and 8.3, now 5.4 and 7.8. It is an eighth more than before the ticket: one more question to the database, which says all about the session at once |
| The question without a proxy, in containers, before and with one time for the whole session, each twice (load 21 to 55) | One at a time 3.8 and 4.0 ms, then 4.1 and 4.8. 16 at once 17.0 and 19.2 ms, then 20.3 and 23.3 |
| The same before and now, three times each (load 18 to 46) | One at a time 4.0, 5.0 and 4.7 ms, now 4.1, 5.1 and 6.8. 16 at once 17, 26 and 33 ms, now 34, 41 and 25. The machine's load decides here, so only the first row says what it costs |

The four real proxies pass their 40 tests with this. The test for one write and the ones for the idle limit were broken by hand, and failed.

**Decided here**

- *The rules are those of the organization that the person came through,* and not also the app owner's. That is what Hallkeep itself goes by. With the stricter of the two, someone would be sent to sign in and straight back, without end. ADR 0007 says it.
- *Being there counts for the organization that someone came through, and for no other* (decided in the review; the spec above says otherwise). It is kept in a table of its own, `session_presence`, a row for each session and organization, which no organization can read. Hallkeep's own pages count for all, and without a row the session itself says it.
- *It is noted after the answer,* one at a time for each session and organization, two at once and at most 1,000 waiting in a copy of the program. More are left to their next request.
- *All that was proven is held against the rules, and not only the time away.* Otherwise someone who comes back after hours and signs in by a way that only a lighter organization accepts would find the stricter one's app open again.
- *The limit is kept to within a minute, on the strict side.* With a limit of one minute it is noted every 30 seconds.
- *A page that asks by itself keeps its person there.* The description of the API, the command's help and the guide say so where the limit is set, and that `longest_hours` ends it.
- *When noting fails, the person is let through.* They may have to sign in earlier, and nobody gets more than the rules give.
- *`hallkeep free-host HOST` changes nothing until the organization is named* with `--from`, since the app is closed to everyone from then on. It says first whose it is. The log has a kind of its own, `host_freed`.
- *The migration takes the front check's address out of every list,* and the address follows from the host. So an app that had lost it works again, and none has to be named.
- *An app can be added without a redirect address,* for a front check. The answer says that nobody can sign in until there is one or the other. Without a front check the list cannot be emptied.
- *The app's own host no longer counts as an origin for requests from a browser* because of its front check, only because of its list. Nothing there asks from a browser.

**Left**

- When someone proves something more, the new session takes the time away from Hallkeep's own pages along, and not what an organization saw of them in its apps. So whoever worked there all morning and is then asked for a second step can be asked for the first once more. It errs to the strict side.
- An open WebSocket counts when it opens and not after, so someone who only works through one seems to be away.
- While copies of an older version still run beside the new one, those send nobody back to an app behind a front check: the address is gone from the list they read.
- The console has no page for the rules or for the front check.
