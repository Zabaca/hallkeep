# 03. Sessions and the one access decision

**Outcome:** the heart: sessions that know what was proven, and one function that says who gets in.

**Read:** ADRs 0004, 0007; research on architecture, sections 2 to 4.

**Owns:** `crates/core`, the wiring of `crates/keys`, their queries in `crates/store`, migration `0002`; refusals R9, R18, R19, R21, R22, R28.

## Build

- **From ticket 03a,** the `keys` crate: wire its ring, signing keys and secrets to their tables. The check value for the ring, rotation called by a timer, and starting without the ring refused, are finished here.
- **Sessions:** cookie hash, new id at each sign-in and each step up, idle and absolute limits from the organization's rules, `session_proofs` written only after a check passed.
- **`decide_access(person, app, session, now)`** returns either a `Granted` value, which only `core` can make and which names the membership, organization, roles and groups, or a `Refused` with one reason: not a member, ended, disabled, no access, a proof is missing (which one), app off. It reads the current rows each time. Whatever issues tokens will take `Granted` by value.
- When a person can open the app through two organizations, the decision says so and asks which one.
- **Roles inside Hallkeep:** owner, admin, auditor (reads everything, changes nothing), member. Permissions are a closed list in `core`; roles are sets of them. Nobody can grant, change or remove a role above their own, and the last owner cannot be removed.
- **Audit events** as a closed list of kinds with typed details; writing one needs the same transaction as the change it records. The actor is a person, an agent, an operator at the machine, or the system.

## Done when

Every reason to refuse has a test through the store with the fixture, and the grant has one for each way (directly, by group, through a served organization). Property tests: no mix of rows grants access to an ended or disabled person. A compile-fail test shows a `Granted` cannot be made outside `core`. No mutant survives in `core`.

## Result

Built 2026-12-24. `decide_access`, `decide_again`, `decide_inside`, `decide_key` and `decide_fully_signed_in` in `core`; sessions, roles, the end of a membership and the audit log in `store`; `hallkeep serve`, which starts only with the right key ring and rotates the signing keys on a timer, and answers no requests yet. Migration `0002`.

**Where the rows are read**

The decision takes ids and reads through a trait that only `store` implements (a test holds that), in one read-only transaction that sees one moment. So no caller can pass in rows or leave a check out. It is written in the documentation of `core`, with an example. What issues a token takes `Granted` by value; it cannot be made outside `core`, copied or stored.

**For the tickets that build on it**

| Ticket | What it needs to know |
|---|---|
| 04 | `Sessions` (start, step up, find by cookie, end) is a trait in `core`, so `signin` can use it. A browser that already has a session: end that one, `start_session` does not. Setup gives the first owner their role with `Acting::operator`, and calls `rotate_signing_keys` once the issuer exists. `serve` is there to be filled |
| 04, 12, 25 | What adds a passkey or changes how someone signs in takes a `FullySignedIn`, which only `decide_fully_signed_in` gives. Its `auth_time()` says how recent that is. Someone who only came through an outside login gets `Missing::AnotherWay`, with no places |
| 04 | `Acting::operator` is allowed in the `hallkeep` crate only, and a test holds that. So the program makes the `Acting` for the first owner and hands it to the store |
| 05 to 25 | Every change in `store` that someone asks for begins with `still_may(by, permission)`, which looks again at whoever acts |
| 05 | `decide_key` and `decide_inside` give an `Acting`, which says what it `may` do. The answer names the agent, not the key. A new agent's role must not be above the caller's `role()` |
| 06 | `Tx<AsPerson>::record` writes `AppOpened` and `AppRefused`, and `Refused::places` says in which organizations' logs. `Granted::proofs` holds only what counts for the organization, so `amr` does not tell of another one |
| 06, 11 | Authorize asks `decide_access`. A code, an access token and a refresh token ask `decide_again` with their app session, because the browser's session may be gone. `Tx<AsPerson>::start_app_session` writes the app session from the `Granted` and takes nothing else. It answers none when the person signed out meanwhile. Signing out of Hallkeep ends no app session. Whether it should is for 11 |
| 13 | Ending a membership takes its roles, groups and direct access away, so someone who comes back starts with nothing |
| 15 | A decision took 6 ms (median of 500, release build, 2,000 members in each organization, database in a container on a busy Mac), where one query in a transaction took 1 ms. Half of it is Postgres working out the walls |

**Checked**

| | |
|---|---|
| Tests | 33 in `core` with 6 examples, of which 2 must not compile; 98 in `store`; 20 in `hallkeep`. `scripts/check` is clean on Postgres 18, and the tests passed three times on 16. Not tried on 17 |
| The decision against 20,000 random mixes of rows | Nobody disabled, ended or without access got in. In one run the mixes let in 420, and asked 195 to choose |
| The same mixes, signed in only through one organization's outside login | Every answer was the same with the person's other memberships and without them |
| 50 step ups of one session at once | One wins |
| Lines broken on purpose | `scripts/mutants` runs on the pull request, and nothing may survive it. By hand, what it does not reach: 12 locks, triggers, constraints and queries, taken out one at a time, each noticed three times out of three |
| By hand | `serve` without a key ring, with a missing file and with another ring: refused with what to do, and without a ring no table is made. With the right one it starts, makes the signing keys of an issuer, and stops on SIGTERM and ctrl-c |

**Decided here**

- *Rules:* `methods` (passkey and password unless the organization says otherwise), `second_step` (yes, for a password or an emailed code), `idle_minutes` (a day) and `longest_hours` (a week). "Everyone comes through our own login" is `methods` with only `outside_login` in it. A rule this version does not know lets nobody into that organization, and is logged as `rules_unreadable`.
- *Limits are each organization's own.* A session remembers its longest time away, so that a visit to a patient organization does not make it fresh for a strict one.
- *Disabling someone ends their sessions and app sessions,* by a trigger, so enabling them brings nothing back.
- *Signing out ends the session that took this one's place,* also when a step up runs at that moment.
- *Changing how one signs in* takes proofs that are enough for every organization of the person's that accepts a means of their own. Someone with only a password and a second step cannot add the passkey that a stricter organization wants: that organization's invitation or a recovery has to do it (12, 25).
- *Reasons:* a session that is over is a missing proof (`sign_in_missing`), and comes before any other reason.
- *Two ways in:* someone is asked which organization whenever they have access through more than one, also when one of them still wants another proof.
- *Owner and admin* have the same permissions. Only an owner makes, changes or ends an owner, and changes an owner's lower roles.
- *A person's sign-ins to Hallkeep are in no organization's audit log,* because they would show it when its people are busy elsewhere. It sees its apps and its console being opened.
- *A step up makes another session,* and an app session moves to it. The database allows that only to the session that says it replaces the old one.
- *How long someone was away* does not count for a refresh. An app renews on its own, so nothing says whether the person is there. The longest time for a sign-in does count.
- *Ending someone's last membership ends their sessions.* The organization is not told whether it was the last.
- *`serve` is new here* rather than in ticket 04, because "does not start without the key ring" needs something that starts.

**Changed in ticket 02's schema** (`0001` in place, so a database made before needs to be made again)

- Ending a membership also ends its app sessions, unused codes and refresh tokens, by the same trigger. A role, group, access, app session, code, token or key that is added while what it belongs to is being ended waits for that and is refused. For that lock a person's scope got a policy on `memberships` that lets no change through.
- Of an app session, code, refresh token or key only its end can change. Not its hash, scopes or address.
- An agent that has ended is given no key. That it has ended is in what `decide_key` reads, since that goes on from `find_key` into the organization.
- A job's data is emptied when it is done, and `upkeep` can remove jobs that are done. A job that is given up has to be marked done too, or its data stays.

**Left**

- That only `store` implements what the decision reads through is checked by reading the source, so an alias of the trait's name would pass.
- An organization cannot see that an owner is disabled, but can work it out: the last enabled owner cannot leave.
- A step up with the outside login of an organization the person is not in fails as `database_refused`, by the walls. The ticket for outside logins should say it better.
- Disabling a person has no command yet. The database ends their sessions when it happens.
- `hallkeep migrate` takes no key ring, so it does not check one.
- Expired sessions are not removed yet.
- The running program does not hold the signing keys yet. Ticket 06 reads them on the same timer.
