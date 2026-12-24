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
