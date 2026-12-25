# 18. Explain this sign-in, and try one

**Outcome:** "I can't get in" is answered in one look, by an admin, a helper or an agent.

**Read:** tickets 06, 11, 14 and their results; `docs/research/console-and-pages.md`.

**Owns:** `explain.rs` in `core`, `store`, `api` and `cli`; `crates/oidc`; `crates/hallkeep/tests/parts/explain.rs`.

## Build

- **Explain:** from the reference on an error page, or a person and an app, the steps in order (the app's request, who signed in and how, what the organization asks for, access, what the app was sent, whether it fetched its token), where it stopped, why, and the fix, with the command that does it. What an app sent is set beside what is registered, with the difference pointed out: a slash, `http`, a port.
- **What if:** the same for someone who has not tried, through the decision itself and without making anything.
- **Try it:** an admin signs in to an app as themselves, up to the moment the app would be told, and sees the claims it would get. Nothing is issued. It works before anyone was given access, and says what others would see.
- **The faults an app reports** (a wrong secret, a code sent twice, a wrong address to return to) are kept with the sign-in they belong to. Secrets, codes and tokens are never kept.
- An organization sees its own people's sign-ins and nothing of what they do elsewhere. The reference of a sign-in through another organization, or of nobody's, is answered like one that does not exist. The owner of an app sees what its app sent, also when it was opened through another organization, but not who that was beyond what the app is told.
- **What a stranger can cause** (an address made up, a million wrong requests) fills neither the table nor the log, is bounded for each network and app, and goes with the other old rows.

## Done when

For each reason in `Reason` and each refusal of the token endpoint a test brings it about and reads the right explanation and fix. The fix, when run, makes the same sign-in work.
