# 11. OpenID Connect complete: refresh, revocation, signing out

**Outcome:** apps can keep people signed in for as long as the organization allows and no longer, and signing out ends what it says it ends.

**Read:** ADR 0007; RFC 9700, 7009, 7662; OpenID RP-Initiated Logout and Back-Channel Logout; `docs/research/proving-it.md` section 1.

**Owns:** `crates/oidc`, `conformance/`, `fuzz/`; in `core`: `oidc.rs`, `tokens.rs`, `jobs.rs`; in `store`: `oidc.rs`, `tokens.rs`, `jobs.rs`, `sessions.rs`; in `keys`: `signed.rs`, `signing_key.rs`; in `hallkeep`: `jobs.rs`, `jobs/sign_out.rs`, `outgoing.rs`, `keys.rs`, `pages.rs`, `tests/oidc.rs`; a file of its own in `signin` for the page that asks before signing out; refusals R3, R7. An app is told of ends from two calls in `store/src/tokens.rs`: `tell_apps_of_ends`, which every change that takes something away makes at its end, and `tell_before_removal`, which whatever removes the sign-ins themselves makes first (removing an app does; 14 does when an app is closed to another organization).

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
| Mutants, in CI | 237 on this ticket's lines: 183 caught, 54 did not compile. In the first run four survived (whose a refused token is said to be, when scopes are compared, and the last moment of the 30 seconds), and at least six ran into the time limit, because a test waited without end for someone who never came. Each is noticed now |

**An answer that was lost.** The next refresh token is not drawn at random: it is an HMAC of the last one, with a salt that is stored beside the hash of the last one. When the same token comes again within 30 seconds, and the next one has not been used, the app gets the next one once more. Nothing that could be used is stored for that: the salt is worth nothing without the token, and the token alone nothing without the salt. Later than that, or when the next one was used, it counts as replayed, and the sign-in to the app ends.

**Decided here**

- *The database tells the apps.* Wherever a sign-in to an app is marked as ended, a trigger ends its code and refresh tokens and queues the job, in the same transaction. The two calls in `tokens.rs` find the sign-ins whose access is gone, or whose app is being removed, those of other organizations included.
- *Access taken away ends the sign-in to the app,* and so does turning the app off. Giving it back later does not bring that sign-in back. Changed sign-in rules end nothing by themselves; the next refresh asks and is refused.
- *An app that outlasts signing out is told of it all the same.* An app that never exchanged its code is not told, since it knows nothing of the sign-in.
- *Giving back any token ends the whole sign-in to the app,* an access token or a used refresh token too. Another app's token is refused and written down, and one that nobody knows is as good as given back.
- *Only an app with a secret can ask about a token,* or anyone could try out tokens they found.
- *Signing out by way of an app:* the ID token ends the sign-in it came with, whoever sits at the browser. The same person is signed out without being asked and goes back by themselves. Anyone else, and everyone whose app sends no ID token, is asked first, and goes back by a link: our pages may not send a form that ends at an app. When anything is wrong with the request, nothing ends, nobody is sent anywhere, and the page has a number to find it in the log by.
- *The public half of a signing key stays for good,* so that an ID token is known however old it is. The private half goes when it always did.
- *Redirects are not followed* when an app is told something, so there is none to check. The address is checked after the name is looked up, in every way that an address can be written, and no proxy is used. `HALLKEEP_OUTGOING_NETWORKS` names what else may be reached.
- *A job is done at least once.* A copy has it for two minutes. If it stops after telling the app and before saying so, the app is told twice. Pauses grow from 10 seconds to 3 hours. What goes to one app is one line, and a copy that is busy with a line takes no more of it, so an app that never answers holds up nobody else.
- *An app is told through which organization someone came,* asked for after the rest was built, since 14 lets an app be opened to others: the claim `organization`, as `{"id": "...", "name": "..."}`, in the ID token and at userinfo, for every app and with every scope. `name` is the short name, which can change; an app goes by the `id`. It is not under the scope `groups`, because groups are left out for exactly the people that an app has to tell apart by this. The answer about a token (introspection) does not have it.
- *A copy without signing keys takes no jobs.* One that started before setup has none for up to a minute, and used up the first tries of the others. The test with two copies found it. This holds for letters too (13).

**Changed outside this ticket's files**

- `store`: migration 0009; `signing.rs`, `signin.rs` (what upkeep removes), `scope.rs`, `access.rs`, `testing.rs`, `lib.rs`, `tests/busy.rs`. `core`: `session.rs`, `access.rs`, `audit.rs`, `lib.rs`. `keys`: `cookies.rs`, `random.rs`, `lib.rs`.
- `signin`: `site.rs` (a session takes the place of another), `sign_in.rs`, `problem.rs`, `lib.rs`, `problem.html`. `hallkeep`: `config.rs`, `serve.rs`, `tests/pages.rs`, `tests/cli.rs`, `tests/support/mod.rs`.
- `api/src/apps.rs` and `cli/src/commands.rs`: only the sentences that said "Not yet". `api/src/log.rs`: a sign-out that was refused no longer reads "was not signed in to".
- `examples/grafana`, `tests/browser`, the README, ADR 0007.

**Left**

- An app that got no answer for longer than 30 seconds, because Hallkeep or its database was away after the token was used up, is taken for a replay and has to send the person to sign in again.
- When someone turns off refresh tokens for an app, those that are out are refused, and work again if it is turned on again before they expire.
- Sign-ins to apps that have ended are never removed from the database. That was so before.
- Nothing in the API or the command ends a membership yet (13), so the Grafana test ends it in the database.
- Grafana takes what someone is there, an admin or a viewer, only when they sign in.
- The long fuzz runs were not made. The targets compile, and the same checks run 5,000 cases each with the tests.
- How long a refresh takes was not measured.
