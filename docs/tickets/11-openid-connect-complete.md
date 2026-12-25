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
