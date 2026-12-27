# 11. OpenID Connect complete: refresh, revocation, signing out

**Outcome:** apps can keep people signed in for as long as the organization allows and no longer, and signing out ends what it says it ends.

**Read:** ADR 0007; RFC 9700, 7009, 7662; OpenID RP-Initiated Logout and Back-Channel Logout; `docs/research/proving-it.md` section 1.

**Owns:** `crates/oidc`, `conformance/`, `fuzz/`; in `core`: `oidc.rs`, `tokens.rs`, `jobs.rs`; in `store`: `oidc.rs`, `tokens.rs`, `jobs.rs`, `sessions.rs`; in `keys`: `signed.rs`, `signing_key.rs`; in `hallkeep`: `jobs.rs`, `jobs/sign_out.rs`, `outgoing.rs`, `keys.rs`, `pages.rs`, `tests/oidc.rs`; a file of its own in `signin` for the page that asks before signing out; refusals R3, R7. An app is told of ends from two calls in `store/src/tokens.rs`, which whatever takes access away makes first: `end_what_rests_on`, with what it takes, and `tell_before_removal`, when an app is removed or closed to an organization.

## Build

- **Refresh tokens** for apps that ask for `offline_access` and are set to have it. Each use gives a new one. A replayed one ends its whole family and the app session, and is written down. An app that sends the same one twice within a few seconds because its answer was lost gets one answer, not a sign-out: decide how, write it here, and test both.
- Every refresh asks `decide_again`. Groups and roles in the new ID token are today's.
- **What signing out of Hallkeep ends:** the app sessions begun from that session. A refresh token given for `offline_access` ends with them unless the app is set otherwise. Write this in the docs in one sentence. **Signing in again is not signing out:** `prompt=login`, `max_age` or a second tab put a new session in the old one's place (`start_session` revokes the old), and the app sessions still name the old one. Carry them over, or one app's `prompt=login` signs the person out of all the others.
- **Revocation and introspection,** for the app the token belongs to and no other.
- **Signing out, started by the app:** `id_token_hint` checked with a function of its own that takes an expired token and nothing else that is wrong, finds the app by the token when `client_id` is left out, and knows keys retired since (they leave the published set 30 hours after they are); a registered address to return to, exact match; without a hint, a page that asks.
- **Signing out, sent to the apps** (back-channel): a job for each app session, tried again with growing delays, given up after a day and written down. The address is the app's registered one, never a private network address unless the operator allows it. Offboarding, disabling someone and ending access use the same jobs.
- The jobs' runner itself (one table, several copies of the program, a crash in the middle), which ticket 33 uses again.

- **Take out "Not yet: it is saved, and nothing comes of it"** wherever `offline_access`, `outlasts_sign_out` and `tell_sign_out_address` are described (`api/src/apps.rs`, `cli/src/commands.rs`; 14 owns both files, so tell it, or take the lines after it), and make the API's description again.
- Both calls say through `told` that they were made, for the walk through the changes. Keep that, or have the walk look for the job.
- A job holds all that telling takes (`SignedOut` in `core/src/jobs.rs`), because the app can be gone by then. The type of its token is there (`TokenType::SignedOut`).
- An app can be open to other organizations, whose sign-ins the transaction that removes it does not see (`tell_before_removal`). Finding them takes a function of the database.

- **Left by the review of 06:**
  - A request that says something it cannot mean is refused, not passed over: `"essential": "true"` as text, `claims` whose `id_token` is a list or text, an unknown `prompt` (`wanted.rs`).
  - A browser with very many request cookies is told to drop a few at a time, not all in one answer (`authorize.rs`).
  - A public app that is sent a secret gets the same answer as an unknown one (`token.rs`).
  - Whoever opens an app in the moment it is removed gets `Error::Reference` from `issue_code`: say what happened, on a page.

## Done when

The OpenID suite's RP-Initiated and Back-Channel Logout plans pass beside Config and Basic. Ending someone's membership ends their Grafana session's refresh within one request. Refusals have tests that swap one thing at a time; 50 refreshes at once leave one family alive or none.

## Result

Built 2026-12-24. An app that is set to have refresh tokens keeps someone signed in for as long as their organization allows, asks again at each refresh, and is told when it is over. Signing out of Hallkeep ends the sign-ins to apps that were begun from there, unless an app is set to outlast it.

**The plans,** release v5.3.6 of the suite, run with `conformance/run`

| Plan | Passed | Passed with a warning | A picture to look at | Not run by the suite | Failed |
|---|---|---|---|---|---|
| Config | 1 of 1 | 0 | 0 | 0 | 0 |
| Basic | 25 of 35 | 2 | 4 | 4 | 0 |
| RP-Initiated Logout | 3 of 11 | 0 | 8 | 0 | 0 |
| Back-Channel Logout | 2 of 2 | 0 | 0 | 0 | 0 |

`oidcc-refresh-token` passes now. `oidcc-server` passed, and has a warning since the ID token names the organization without being asked: the suite points out every claim that no scope asked for. Of the eight pictures one is not what the suite would like to see: when an app sends no ID token, it looks for an error page, and Hallkeep asks the person, as the standard lets it. `conformance/expected.json` has the reason for each.

**Tried with the real program**

| What | Outcome |
|---|---|
| 50 refreshes at once with one token | all 50 got the same next token, and one family was left. Of 50 more a minute later none got anything, and the family had ended, with one entry in the log |
| Grafana | It asks again when its token is over. With the membership ended, the next request to it after that was refused |
| Two copies of the program, 20 sign-ins to one app and 12 to one that never answers, all ended by one sign-out | the first app heard of each of its 20 once, and the other's 12 were still waiting |
| A code given just before signing out | refused |
| Taking access away among 2,000 to 100,000 people, and in 3000 organizations | below |
| An app removed while someone opens it, stopped at each place where the two can meet | they are told that something changed. After the second round 30 of 1,896 openings were still answered as a fault of Hallkeep's (500), though this Result said otherwise: the database refused the row with the id that an app knows a person by, and the row with the sign-in behind a front check could be refused the same way. Two tests hold them now |
| The upgrade over a filled database, with a login that is no superuser | 0009 changes no row that is there. Whoever was signed in to an app before it signs in once more |
| 20 ends that an app refuses, and one that it takes | the good one was taken in under a minute of the test's clock. Before, never |
| An end that an app can take, behind 20 and behind 60 that it answers with 500 | told within 20 minutes and within an hour of the test's clock, and within a minute when those had been tried before. Before, 3.3 hours behind 20 and 23 behind 100 |
| 20 ends at an address where nobody listens, and then the right address | all told in 6 seconds, and at the new one |
| An app that was silent for 3, 4 and 9 hours | told at most 15 minutes after it was well, and everything that waited within a minute of that |
| 20 organizations with 20 silent apps each, and 20 with one app that takes 9.5 seconds | another organization's app was told after 10 seconds. Before, not in 200 and in 300 |
| Taking access away from someone with 120,000 open sign-ins, eight ways at once (membership, access, group left, group removed, disabled, app turned off, app removed, signing out) | each answered in 8 to 25 ms, and nothing worked after it. Writing the ends down took a job 13 to 19 s |
| Asking for work with 500,000 jobs waiting | about 20 ms, and 0.84 s before the review |
| Mutants, in CI | 237 on this ticket's lines: 183 caught, 54 did not compile. In the first run four survived (whose a refused token is said to be, when scopes are compared, and the last moment of the 30 seconds), and at least six ran into the time limit, because a test waited without end for someone who never came. Each is noticed now. In the third round one survived: it had upkeep ask a hundred times where once is enough, and the line is written so that this is noticed |

**What it costs to take a grant away,** on a Mac, the first call on a fresh connection, in an organization with 40 apps, 50 groups, 5 of them for each person, and one group that everybody is in. Measured once, with 5, 10 and 40 apps opened by each person, each with fresh statistics and with none at all: the lowest and the highest of the six.

| People | The grant of the group of all | Of a group of a tenth | Of one person |
|---|---|---|---|
| 2,000 | 63 to 99 ms | 36 to 62 ms | 9 to 16 ms |
| 5,000 | 136 to 176 ms | 68 to 84 ms | 8 to 12 ms |
| 10,000 | 265 to 473 ms | 150 to 249 ms | 6 to 12 ms |
| 100,000, 5 and 10 apps opened | 3.3 to 4.3 s | 1.5 to 2.0 s | 8 to 10 ms |
| 100,000, 40 apps opened (4 million admissions) | 7.1 to 7.9 s | 1.5 to 2.0 s | 8 to 10 ms |

Until the third look this held only where everybody had opened every app, which was the one shape that was measured. With 5,000 people who had opened 10 of the 40 apps, Postgres took another plan, compared every admission with every member and was given up after 15 s, with nothing saved. Now the function goes from the members to each one's admission by its index, written so that Postgres has no other way to choose, and the other functions of 0009 the same. The test counts the rows that are read, in two shapes, with and without statistics, on fresh connections; the function from before reads 1,001,000 admissions there.

**What a sign-in to an app costs when Postgres counted long ago** (migration 0027), on a busy Mac, in an organization of 5,000 people, 200 groups with 11 for this person, and 100 apps, with 20,000 sign-ins open. Under 121 made-up counts of all tables at once, 11 times each: the median at the best and at the worst count, and the slowest of all.

| | Before | After |
|---|---|---|
| To decide who gets in | 46 to 1,300 ms, 1,491 ms | 4 to 12 ms, 44 ms |
| To begin the sign-in | 35 to 499 ms, 654 ms | 4 to 11 ms, 55 ms |
| In that, to look for older ones of the same browser | 0.5 to 333 ms, 496 ms | 0.4 to 5 ms, 11 ms |

With fresh counts the decision took 45 ms, and takes 5. Two things did it. A wall that asks for a person's groups read who is in every group, four times for one decision. And by some counts Postgres compiled the statement first, which took 820 ms; Hallkeep's transactions now turn that off. The last row needed nothing else: by some counts it still reads every open sign-in. The decision could still read all memberships.

**What the walls read of everybody's** (migration 0028), with 100,000 people in 21 organizations, 5,000 of them in this one with 20,000 sign-ins open. Each function and policy that asks what a person reaches was asked by itself, and each step of a sign-in was done, 8 times, with fresh counts and by seven old ones.

| | Read whole, with fresh counts | Before, fresh | After, fresh | After, the worst median by an old count |
|---|---|---|---|---|
| `person_app_sessions()`, for each code and token | `people` 100,007 and `app_sessions` 20,008 | 27 ms | under 5 ms | 6 ms |
| The wall on `roles` | `membership_roles` 100,006 | 27 ms | under 5 ms | 9 ms |
| To decide who gets in | `membership_roles`, `access` 26,075 | 35 ms | 8 ms | 11 ms |
| The page of somebody's apps | the same | 39 ms | 7 ms | 16 ms |
| To open an app: decide, write the code and take it | all of these | 72 ms | 31 ms | 62 ms |
| To refresh a token | `people`, `app_sessions` | 33 ms | 11 ms | 14 ms |

Nothing else was read whole with fresh counts: the other functions (`person_memberships()`, `person_organizations()`, `person_groups()`) and the policies on `organizations`, `groups`, `group_members`, `membership_roles`, `app_organizations`, `apps`, `access`, `subjects` and `audit_log` read under 300 rows. By one old count `person_app_sessions()` was given up after 15 s, so nobody could finish signing in to an app. By two, the decision read the memberships of all 100,000 also with the new walls, and took 54 and 61 ms until its own statement was changed; it takes 11 now.

By some old counts a step still reads the memberships of its own organization, up to five times, which does not show in the time at 5,000 people. More people in one organization were not measured.

A group's grant has a row to change for each member who loses the app. A mark that covers them all, as for an app, would have to know who has another way in.

The other changes, measured in the second round with 10,000 and with 100,000 people: one member out of a group 19 and 18 ms, a membership ended 19 and 20 ms, an app turned off 20 and 36 ms, an app removed 22 and 40 ms. They were not measured again. Somebody else opened an app meanwhile and waited for no lock.

**An app that 3000 other organizations have,** one person signed in to it in each, measured once: its role removed 0.94 s, the app turned off 0.82 s. Everybody was out when that was answered, and each of the 3000 was then told of once.

**An answer that was lost.** The next refresh token is not drawn at random: it is an HMAC of the last one, with a salt that is stored beside the hash of the last one. When the same token comes again within 30 seconds of its use, and the next one has not been used, the app gets the next one once more. Nothing that could be used is stored for that: the salt is worth nothing without the token, and the token alone nothing without the salt. Later than that, or when the next one was used, it counts as replayed, and the sign-in to the app ends.

**Decided here**

- *The database tells the apps.* Wherever a sign-in to an app is marked as ended, a trigger ends its code and refresh tokens and queues the job, in the same transaction. The two calls in `tokens.rs` end the admissions that rested on what is taken, those of other organizations included.
- *Each change says what it takes, and pays for that alone.* `take_away` works with a type (`Ended`) that only those calls give, `Ended::no_access()` for a change that takes no access, like a new secret, or `Ended::by_the_database()` where a trigger does it: the end of a membership, and an app turned off. The walk through the changes holds what each ended against a look at everything, for every change there is (`changes::whoever_loses_access_is_signed_out_and_nobody_else_is`).
- *Access taken away ends the sign-in to the app,* and so does turning the app off. Giving it back later does not bring that sign-in back. Every sign-in rests on an **admission**, one row for a member and an app, which ends when access does: from then on the sign-ins are over, however many there are, and nobody who takes access away waits for them (ADR 0007, "a sign-in to an app rests on an admission"). A job from the same transaction writes the ends down, 500 at a time, and tells the apps.
- *A session has at most 50 sign-ins to one app that the app never took up, and 500 that it did.* The oldest of the same kind gives way. An app that never exchanged the code knows nothing of the sign-in, and any page can have a browser begin such, so they never cost anybody the one they work with, in an app or behind a front check. Most apps keep one sign-in for a browser. One that keeps one for each tab loses the oldest at the 501st, and sends that tab through Hallkeep once more.
- *What is over is removed:* a sign-in a day after it ended, one that nobody ended when it is 30 days old and nothing it was given works any more, and one whose app never fetched its code an hour after the code ran out, 1,000 of each at a time. Changed sign-in rules end nothing by themselves; the next refresh asks and is refused.
- *An app that outlasts signing out is told of it all the same.* An app that never exchanged its code is not told, since it knows nothing of the sign-in.
- *Giving back any token ends the whole sign-in to the app,* an access token or a used refresh token too. Another app's token is refused and written down, and one that nobody knows is as good as given back.
- *Only an app with a secret can ask about a token,* or anyone could try out tokens they found.
- *Signing out by way of an app:* the ID token ends the sign-in it came with, whoever sits at the browser. The person is signed out without being asked, and goes back by themselves, only when that sign-in was begun with the session of this browser. Anyone else, and everyone whose app sends no ID token, is asked first, and goes back by a link: our pages may not send a form that ends at an app. When anything is wrong with the request, nothing ends, nobody is sent anywhere, and the page has a number to find it in the log by.
- *Signing out after days away* ends the sign-ins that this browser's session began, also when that session is over by its time. The page then asks without saying who it was, since whoever sits there now has shown nothing. The session is kept for that for as long as such a sign-in is there.
- *The public half of a signing key stays for good,* so that an ID token is known however old it is. The private half goes when it always did.
- *Redirects are not followed* when an app is told something, so there is none to check. The address is checked after the name is looked up, in every way that an address can be written, and no proxy is used. `HALLKEEP_OUTGOING_NETWORKS` names what else may be reached.
- *A job is done at least once.* A copy has it for two minutes. If it stops after telling the app and before saying so, the app is told twice. What goes to one app is one line, and a silence has all of it wait, for 10 seconds at first and a quarter of an hour at most. What was never tried goes before what was, and waits a minute at most in a line that was silent, since that is the best sign of whether the app is there. An answer that refuses is that job's own: it is tried again about a minute, an hour, six hours and a day after the first and then given up, and the others go on. So an app that is away behind a proxy that answers 404 or sends to a sign-in page is told when it is back. No connection, no answer in time, 5xx, 408, 425 and 429 are a silence; every other answer is a refusal, a redirect too. Nothing is given up without a try. An app is told at the address it has by then, and one that was removed at the last one it had. Of a copy's 32 places one kind of work has at most 16, one organization's apps 8 and one line 4, whoever has the least goes first, then the organization whose last turn is the longest ago, and lines that failed the last time go last, one job at a time and 8 at most. So neither an app that never answers nor an organization with a hundred of them holds up anyone else, nor a letter.
- *An app that cannot be told is named,* with what is wrong in plain words and since when: in the audit log of the organization it belongs to from the second silence in a row, and when it is given up also in that of each organization whose people they were. What is given up is counted for an hour and is one entry for an app, with how many it were and the number of the first. The program's log has one line at once and one with the count when the hour is over. Before, an app that refused 100,000 ends made as many entries. Nothing more is said of the network than that an address is not public.
- *No more than 256 KiB is read* of what an app answers, certificates and any number of answers like `103` included. The library that was used has no such limit, so `outgoing.rs` makes the connection itself, with hyper and rustls.
- *A salt goes 50 seconds after the token was used,* within ten seconds of it: the 30 seconds, and the 20 that a request which came at the last moment may take. The one before it goes as soon as the next token is used.
- *A code or refresh token that belongs to nobody is not written down* and gets no number, since anybody can make them up without end. When 10b's counted refusals are in, it can be one entry with a count. A wrong `grant_type`, a refresh token that ran out and another app's token still write one each, which anybody can cause with the id of an app that has no secret: that is left to 10b's counting too.
- *An app is told through which organization someone came,* asked for after the rest was built, since 14 lets an app be opened to others: the claim `organization`, as `{"id": "...", "name": "..."}`, in the ID token and at userinfo, for every app and with every scope. `name` is the short name, which can change; an app goes by the `id`. An app behind a front check is told the same: `Hallkeep-Organization-Name` beside the id, and the claim in its token. It is not under the scope `groups`, because groups are left out for exactly the people that an app has to tell apart by this. The answer about a token (introspection) does not have it.
- *A copy without signing keys takes no jobs.* One that started before setup has none for up to a minute, and used up the first tries of the others. The test with two copies found it. This holds for letters too (13).

**Changed outside this ticket's files**

- `store`: migration 0009; `signing.rs`, `signin.rs` (what upkeep removes), `scope.rs`, `access.rs`, `walls.rs`, `testing.rs`, `lib.rs`, `tests/busy.rs`, and a few lines in `manage.rs`, `changes.rs` and the tests of `roles.rs`. `core`: `session.rs`, `access.rs`, `audit.rs`, `lib.rs`. `keys`: `cookies.rs`, `random.rs`, `lib.rs`.
- `signin`: `site.rs` (a session takes the place of another), `sign_in.rs`, `problem.rs`, `lib.rs`, `problem.html`. `hallkeep`: `config.rs`, `serve.rs`, `tests/pages.rs`, `tests/cli.rs`, `tests/support/mod.rs`.
- `api/src/apps.rs` and `cli/src/commands.rs`: only the sentences that said "Not yet". `api/src/log.rs`: a sign-out that was refused no longer reads "was not signed in to", and an app that could not be told is there with why and since when. The workspace's `Cargo.toml`: `tokio-rustls`, `rustls-platform-verifier` and `tower-service`, which were there by way of others.
- `examples/grafana`, `tests/browser`, the README, CONTEXT.md (**admission**), ADR 0007.
- 15, which was merged first: `front-check/src/lib.rs` tells the organization's name, and `store/src/front_check.rs` begins no session for a sign-in that is over by what it rested on. An app behind a front check now asks for a new sign-in when access was lost and given back, as every other app does; its tests and `docs/front-check/README.md` say so. The app behind the proxies in `tests/front-check/app.ts` lost the end of a long answer when the connection did not take it at once, and does not any more.

**What 14 says to it,** one line for each

- An app's role removed, also in the other organizations: `tx.end_what_rests_on(Gives::Role(id)).await?` before the role is deleted. It takes one lock for the role and one for the app, whatever the number of organizations.
- An app closed to an organization: `tx.tell_before_removal(app, Some(to)).await?` before the row is deleted.
- An app given up by the organization that it was opened to: `tx.tell_before_removal(app, Some(own)).await?`, the same.
- Saying no to an offer, a key's maker with less to say, settings: `Ended::no_access()`.
- Each closure given to `take_away` returns that as its third value, and each such change gets a line in the list of `changes::whoever_loses_access_is_signed_out_and_nobody_else_is`.

**Left**

- To sign in and open an app twice costs Postgres about a quarter more than before this ticket: 78 people at once with one processor for Postgres took 6.2 to 6.5 s, and 4.8 to 5.1 s on main, each measured twice. It is what each decision asks of the admission, spread over some thirty statements, and no single one stands out. With processors to spare there is no difference (0.24 s in both).
- Upkeep removes at most 100 portions of a kind in one go. What is left goes with the next, ten minutes later.
- To ask for work with 50,000 lines waiting takes 0.7 s, since it looks at the first of each.
- With very many organizations whose apps are slow the wait of another grows with their number. 13's spec has it, because 13 makes a second organization possible.
- An app that got no answer for longer than 30 seconds, because Hallkeep or its database was away after the token was used up, is taken for a replay and has to send the person to sign in again.
- When someone turns off refresh tokens for an app, those that are out are refused, and work again if it is turned on again before they expire.
- A thief who sends each refresh token within 30 seconds after the app did gets the same next one as the app, and goes unnoticed for as long as they keep that up. To give the answer only once more would not stop them, and to refuse would sign out honest apps whose two workers refresh at once. An app with a secret is not open to this without the secret.
- A copy of the database made within a minute of that use still has the salt. With the used token it gives the next one.
- Someone with an ID token of their own, at another person's browser, can tell whether anybody is signed in there: they are asked, or sent on at once. The protocol has no way round it that we know of. It is in `docs/refusals.md`.
- The browser drops its session cookie when it is closed. After that, signing out by way of an app ends that one sign-in and no other.
- Nothing in the API or the command ends a membership yet (13), so the Grafana test ends it in the database.
- Grafana takes what someone is there, an admin or a viewer, only when they sign in.
- The long fuzz runs were not made. The targets compile, and the same checks run 5,000 cases each with the tests.
- How long a refresh takes was not measured.
