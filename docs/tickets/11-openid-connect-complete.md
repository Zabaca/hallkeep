# 11. OpenID Connect complete: refresh, revocation, signing out

**Outcome:** apps can keep people signed in for as long as the organization allows and no longer, and signing out ends what it says it ends.

**Read:** ADR 0007; RFC 9700, 7009, 7662; OpenID RP-Initiated Logout and Back-Channel Logout; `docs/research/proving-it.md` section 1.

**Owns:** `crates/oidc`, its module in `store`; refusals R3, R7.

## Build

- **Refresh tokens** for apps that ask for `offline_access` and are set to have it. Each use gives a new one. A replayed one ends its whole family and the app session, and is written down. An app that sends the same one twice within a few seconds because its answer was lost gets one answer, not a sign-out: decide how, write it here, and test both.
- Every refresh asks `decide_again`. Groups and roles in the new ID token are today's.
- **What signing out of Hallkeep ends:** the app sessions begun from that session. A refresh token given for `offline_access` ends with them unless the app is set otherwise. Write this in the docs in one sentence.
- **Revocation and introspection,** for the app the token belongs to and no other.
- **Signing out, started by the app:** `id_token_hint` checked with a function of its own that takes an expired token and nothing else that is wrong; a registered address to return to, exact match; without a hint, a page that asks.
- **Signing out, sent to the apps** (back-channel): a job for each app session, tried again with growing delays, given up after a day and written down. The address is the app's registered one, never a private network address unless the operator allows it. Offboarding, disabling someone and ending access use the same jobs.
- The jobs' runner itself (one table, several copies of the program, a crash in the middle), which ticket 33 uses again.

## Done when

The OpenID suite's RP-Initiated and Back-Channel Logout plans pass beside Config and Basic. Ending someone's membership ends their Grafana session's refresh within one request. Refusals have tests that swap one thing at a time; 50 refreshes at once leave one family alive or none.
