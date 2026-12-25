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

## Result

**Built**

- *Explain:* `GET /api/v1/organizations/{organization}/explanation`, and `hallkeep explain`, from a reference or from a person and an app. It says the steps in order, where it stopped, a code that never changes, why, what the app was told, what was sent beside the nearest registered address, whether it is mended by now, and the fix: who does it, whether the caller may, and the requests or commands ready to be sent. Whoever may read the log may ask: auditor, helper, admin and owner (`docs/roles.md`).
- *It is told from what decided.* A sign-in that happened is read from the audit log, which has the `Reason` or the fault as it was found. What would happen now is asked of `judge_opening`, which is the decision. Each `match` over `Reason` and `RequestFault` names every one, so a new one does not compile before it has its step, its words and its fix.
- *What if* is the same question for someone who has not tried.
- *Try it:* `/oauth/try` and `hallkeep try APP [--sent ADDRESS]`. Someone who looks after an app opens it as themselves and reads the first thing that is wrong with what it asks for, or the claims that it would get, and what stands in their own way and in that of others. The request is read by the same functions as a real one. No code, token, admission or entry is made, and nobody is sent to the app.
- *The faults that an app reports* are in the log with the sign-in they belong to (`sign_in`), where the app came with them (`asked_at`) and what it was answered (`told_app`). Of an address, what stands before an `@`, after a `#` or behind a name in the query is cut out before it is written.
- *Migration 0016* drops `sign_in_steps`, which nothing ever wrote to.

**Measured** once, in a debug build on a busy machine, with 200,000 entries in the log about one sign-in of one person: an explanation by person and app took 11 to 15 ms. It took 500 ms before the lookups were bounded; now each reads at most the newest 1000 entries that an index finds. A sign-in writes nothing more than before, only two more fields in the entry it had.

**Tested**

- Each of the 9 reasons and the 27 faults is brought about as an app or a person does it, explained by the command, and what that prints is typed into a shell. Then the same sign-in works. What is not done in Hallkeep, the test does at the app or as the person. Three are in no organization's log, so their reference is answered with what else to ask and not with an explanation of their own: `person_disabled`, `another_way_missing` and `app_unknown`. Two reasons are mended in the test with SQL, because Hallkeep has no command for it yet: a person who is disabled, and a membership that ended.
- For random rows: whoever mends a reason gets further or in, and never back to a step before it. Only someone who may read the owner's log tries an app.
- By hand, with `--help` alone, six broken set-ups on a real server. What stopped me is changed: the bare command says what it wants, a page that only a person saw no longer says that the app was told, and an address at another place is told with its warning first.

**Decided here**

- *The owner of an app is told that someone was turned away because it is off or not open to them,* and not who. That they are disabled, or need another way to sign in, is in no organization's log (ADR 0002). An organization that asks for such a reference gets the answer for one that never was.
- *Someone who came through another organization* is named there alone. The app's owner reads what the app sent, and the other organization does not.
- *An app that proved its secret* gets codes and refresh tokens that nobody knows written down. In the name of one without a secret anybody can make one up, so those are not.
- *An address at another host, port or scheme* is never offered as a command to run, since whoever answers there could sign in as people.
- *A refusal is told also when it cannot be written down.* The reference then finds the line in the program's own log. A sign-in that works still needs its entry, which is written with the code (ADR 0007), as before.
- *A test sign-in is for the app's own organization.* Everyone else gets one answer, whether there is such an app or not.

**Changed outside this ticket's files**

- `core`: `access.rs` (`Tells`, `decide_trying`, `Refused::app_owner`), `audit.rs`, `oidc.rs`, `session.rs`, `signin.rs`, one line in `roles.rs`. `store`: `oidc.rs`, `sessions.rs`, `signin.rs`, `organization.rs`, `audit.rs`, `walls.rs`. `api`: `log.rs`, `fields.rs`. `cli`: `run.rs`, `problem.rs`.
- `signin`: the page of a test sign-in with its template and style. `hallkeep`: `pages.rs`, `tests/oidc.rs`, `tests/ended`, `tests/api.rs`, `tests/parts/mod.rs`. `tests/browser/app.spec.ts`. `CONTEXT.md`: explanation, fault, reference.

**Left**

- How many entries a stranger can cause is 10b's. When it is merged, `/oauth/try` and `/oauth/tried` belong in its list of what a stranger reaches, and the entry for a second organization is written only when the first is.
- Whoever runs Hallkeep has no command for a reference that is no organization's, nor one that enables a person.
- "Invite them again" is said without a command until 13 has one.
- An admin of an organization that an app was opened to cannot try it.
- A test sign-in does not look at apps behind a front check, nor at `id_token_hint`.
