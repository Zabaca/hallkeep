# 05. The API and the command: add an app, give access

**Outcome:** a program with a key can add an OIDC app and choose who may use it, and gets errors it can act on.

**Read:** ADRs 0005, 0006.

**Owns:** `crates/api`, `crates/cli`, their queries in `crates/store`, migration `0004` (`version` on what it changes, idempotency keys); refusals R17, R19, R20, R23.

## Build

- People are shown by their membership's id, never by the person's own (ADR 0002).
- Routes under `/api/v1/organizations/{organization}/...`, where the organization can be given by id or by its short name. For now: the organization, people (list, show), groups (create, members), apps (create, list, show, change, remove, new client secret), access (grant to a person or a group, list, remove), keys (create, list, end), and the audit log (list with filters). `/api/v1/me` says who is calling and what they may do.
- **One shape for every route:** a permission is declared where the route is declared, and a route without one does not compile or fails a test that walks the route table. The same test runs every route as organization B on A's ids and expects "not found", and as a member without the permission.
- **Who calls:** a key (`Authorization: Bearer`), or the console's session cookie. With the cookie, a write needs our own `Origin`.
- **Errors:** `application/problem+json` with `code` (stable, listed in one enum), `title`, `detail`, `fix`, `field` when one is wrong, `reference`. All faults in a body are reported at once. Unknown fields are refused, naming the nearest known one.
- **Lists** use cursors. **Changes** use `PATCH` with merge semantics: a field left out is untouched. Objects carry a `version`; a change with an old `If-Match` is refused.
- Creating takes an `Idempotency-Key`. Objects have a `name` slug, unique in the organization, that files and commands use.
- Adding an app answers with everything the app's own settings page needs, and the secret once. A new app lets nobody in, and the answer says so.
- **The description:** OpenAPI from `utoipa` at `/api/openapi.json`, with an example for every body, and committed as `docs/api/openapi.json`; a test fails if they differ.
- **The command:** `hallkeep` against a server (`--server`, `--key`, or `HALLKEEP_SERVER`, `HALLKEEP_KEY`, or a saved profile with the right file mode): `app add|list|show|remove`, `access grant|list|remove`, `group ...`, `person list`, `key create|list|end`, `audit`. Readable output for a person, `--json` for a program, exit codes that mean something, errors with the fix. `hallkeep key create --owner` on the machine itself makes the first key.
- Limits on body size, time and requests per key.

## Done when

With a fresh server, using only the command: add an app, grant it to a group, read the audit log and see who did it. The two walking tests pass, and fail when a permission is taken away.

## Result

Built 2026-12-24. 24 routes under `/api/v1`, their description at `/api/openapi.json`, and the command. Migration `0004`. The README says how to add an app with it.

**For the tickets that build on it**

| Ticket | What it needs to know |
|---|---|
| All with a route | A route is one `Route` in its module's list in `crates/api`: permission, what it takes, what it answers. It is then served, described and walked by the tests. Add its permission to `NEEDS` in `crates/hallkeep/tests/api.rs`, and write `docs/api/openapi.json` again (the command is at the top of `crates/api/src/lib.rs`) |
| All with a change | In the store, `Store::change` judges the actor again in the change's own transaction. A new change also goes into `every_change` in `manage.rs`, whose test has the actor's key and session end first |
| 06 | Adding an app already tells people the addresses in `core::OidcAddresses`, the scopes `openid profile email groups roles`, and that the secret goes by `client_secret_basic` or `client_secret_post`. They have to answer there, and so |
| 06 | An app's secret is a `TokenKind` of its own (`hk_app_`), kept as a hash. A new one replaces the old at once |
| 21 | The console calls the same routes with its session cookie. A change needs `Origin` to be the issuer. `/api/v1/me` lists the person's organizations, and in one organization what they may do there |

**Checked**

| | |
|---|---|
| Tests | 15 in `api`, 11 in `cli`, 127 in `store`, 94 in `hallkeep`, of which 27 are for the API and 10 for the command. `scripts/check` is clean on Postgres 18, the pages in a browser too |
| A key ended while its changes wait | A change is held up by a row someone else has locked, and the end is sent 300 ms later: nothing is saved after the end was answered, for a key, an agent, a role, a membership, a disabled person and a session. With the locks taken out the tests fail. 24 changes and ends at once, in two organizations: no deadlock counted by Postgres |
| How many changes | One organization's changes are made one at a time: 152 a second from one caller, 216 from 16 at once, unoptimized, on a laptop with Postgres in a container |
| A client made from the description | `scripts/test-api-types`, part of `scripts/check`: openapi-typescript 7.13 makes the types, and the 41 examples and some uses compile against them. The description as it was before fails it |
| The two walking tests | Each fails when a permission is taken away: with one route declared to need less, the table no longer fits `NEEDS`; with the check left out, a member gets an answer. With only the declaration changed, the store still refused the change |
| Mutants | 204 on this ticket's lines in `core` and `store`. Three survived, and showed two things no test looked at: that ending a key is written down once, and that an app without a secret cannot turn PKCE off. Both have a test now. `api` and `cli` are not in `scripts/mutants` |
| Done when | One test starts the program on an empty database, sets it up through its pages, and from then on uses only the command: a key, an app, a group, access, and the audit log with who did it |
| By hand, as a stranger | About 60 mistakes with the command: wrong names and ids, missing rights, ended and foreign keys, wrong servers. What misled was reworded |
| Not checked | Other generators than that one. Windows, where a profile's file mode is not looked at. The limits under real load. How a language model fares with it |

**Decided here**

- *Not there and not yours are one answer,* `organization_not_found` or `app_not_found`, in the same words. So is an organization that a session through another's outside login says nothing of.
- *A key belongs to one organization,* so a wrong organization in the address is answered with the name of the right one. That tells the caller only about itself.
- *Whoever may not do a thing learns nothing about what they sent:* the permission is judged before the body is read.
- *An `Idempotency-Key` counts for a day, for one actor.* The same request again answers with what was made, without the secret, which was shown once. Another request with the same key is refused.
- *No secret in a key's or an app's list,* and none in the audit log.
- *An organization's changes are made one at a time.* Each takes the organization's row first, then the rows that say its actor still stands (key and agent, or person, membership and session), and holds them until it is saved. So an end waits for the change under way, and what comes after the end finds it. Locking only the actor's rows was not enough: many changes share such a lock, and the end could wait for as long as they kept coming. Reading waits for nobody.
- *No key outlives the one that made it.* Without `expires_in_days` it works for 90 days or until its maker's ends. The list says who made each key.
- *At most 20 faults are told,* and the rest counted. Everything at once was the wish, and a short request can have thousands.
- *`If-Match` and `Idempotency-Key` are refused where they mean nothing,* `header_not_taken`. Only apps have a version, and a new secret for one takes `If-Match` too.
- *The audit log keeps `name` and `title`* of an app, a group and an organization, as everywhere else.
- *An agent keeps its role.* A key for an agent that is there cannot give it another one, and nobody makes or ends a key above their own role.
- *Limits:* 64 KiB for a body, 100 requests at once and 10 a second after that for each key or session, 200 items on a page. The API gives up on a request after 15 seconds, before the server does after 20, so that the caller is told in its own form.
- *The command sends a key only to the server it was saved with,* never follows a redirect with it, and asks for `https` unless the server is this machine or `--allow-http` is given.
- *An error's `fix` speaks of the API; the command turns it into commands.* Exit codes are in `hallkeep --help`.
- *Beyond the list above:* `app change`, `app new-secret`, `group show` and its members, `whoami` and `profile`, since an agent would otherwise have to leave the command for them.

**Changed outside this ticket's files**

- `core`: the `Management` trait and its types, `OidcAddresses`, 13 kinds of audit event, `Role::reaches`. `api` may not use `store`, so what it asks for has to be there.
- In the first round of fixes: `core`'s `Mention` in the place of `Named` for apps, groups and organizations, which also touched `signin` (two words); the locks in `store`'s `roles`, `sessions` and `keys`; `scripts/check`, `scripts/test-api-types` and `tests/api-types`.
- `crates/hallkeep`: the API mounted in `serve`, the commands, and `key create --owner`, which works in the database at the machine itself.
- `store`: expired idempotency keys go with 04's upkeep.
- `CONTEXT.md`: the word **profile**.

**Left**

- For ticket 17: ending an agent with all it made, and what becomes of keys whose maker left.
- For ticket 10: how long an answer may stay unread, and the burst that a new key has.
- An unknown key is not counted against any limit, and the limits are per copy of the program (R25).
- Not in the API yet: changing the organization itself, an app's roles in access, a group's outside id, and seeing at once everyone who can open an app through all their groups.
- Listing access for a person shows what was given to them directly; the answer and the description say to ask for their groups too.
