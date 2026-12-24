# Architecture, read from the rivals

> Research from 2026-12-23, kept as it was reported. It is evidence, not a decision: the decisions are in [docs/adr](../adr/README.md). Versions and prices were true on that date.

Hallkeep architecture from the rivals: plain tables, one access check, one issuer, and three ADR gaps that need a ruling.

Proposals are my judgment; linked claims are what I read. (t) = only the advisory title read. Advisories open at github.com/OWNER/REPO/security/advisories/ID.

## Decide first
1. Plain Postgres tables plus an audit log, no event sourcing.
2. One issuer URL, signing key set and passkey domain per installation, stored as data, never taken from a request.
3. One function, `decide_access`, behind every sign-in, code, refresh and front check.
4. A session records what was proven and for which organization. Organization A's outside login never counts for B, nor for changing the person's sign-in methods.

**Gaps in ADR 0002**
- An app belongs to one organization, but in app login its customers are other organizations. Add `app_organizations` now.
- Nobody owns a shared person. If A's admin can reset their passkey or change their email, A can enter B. Proposal: admins may only trigger recovery to the person's own verified address.
- The person id an app receives (`sub`) can never change. One id everywhere lets two organizations discover a shared person. Proposal: one per person per organization that owns the app.

## 1. Tables
Ids are made by the server. Organization-owned tables carry `organization_id`, and foreign keys include it, as [Logto does](https://github.com/logto-io/logto/blob/master/packages/schemas/tables/organization_role_user_relations.sql). Add row-level security as a backstop.

- `organizations`: name, look, rules (methods allowed, second step, required outside login)
- `people`: name, disabled_at
- `person_emails`: address, verified_at; unique on lowercase address where verified, so an unverified one reserves nothing
- `memberships`: person, organization, email shown there, ended_at; unique (organization, person); ended, never deleted
- `invitations`: address, token hash, expires_at, accepted_at
- `groups`, `group_members`
- `roles`: organization, app (null = inside Hallkeep), key; `membership_roles`
- `issuers`: origin, passkey domain; one row at first
- `apps`: owner organization, issuer; `app_organizations`
- `subjects`: owner organization, person, sub; unique both ways
- `oidc_connections`, `saml_connections`, `front_checks`: one table each, keyed by app
- `access`: organization, app, role, and exactly one of membership or group (CHECK)
- `passkeys` (credential id unique, passkey domain NOT NULL), `passwords`, `second_steps`
- `outside_logins`: organization, settings; `outside_identities`: unique (outside login, their subject)
- `sessions`: cookie hash, person, expires_at, revoked_at
- `session_proofs`: session, method, outside login, organization, proven_at
- `app_sessions`: session, app, membership, own `sid`, issuer
- `auth_codes`: hash, app, redirect URI, PKCE challenge, app session, expires_at, used_at
- `refresh_tokens`: hash, family, app session, expires_at, used_at
- `signing_keys`, `audit_log` (insert only), `jobs` (provisioning and logout: app, attempts, next_at, last_error, unique key)

**Painful to change later**
- **Ids:** Zitadel accepted caller-chosen ids, which allowed cross-organization takeover (GHSA-68mv-8rxc-2rrr, GHSA-5gr8-8wfj-3rhc). Put a customer's id in `external_id`.
- **Conflicting rules:** check each organization's rules when an app is opened, and ask only for the missing proof.
- **Issuer:** apps pin it. A custom domain later is a new `issuers` row; existing apps keep theirs.
- **Passkey domain:** changing it [stops registered passkeys working](https://github.com/sebadob/rauthy/blob/main/book/src/config/passkeys.md). Sharing across domains works in Chrome and Safari, and [Chrome caps it at 5 labels](https://web.dev/articles/webauthn-related-origin-requests). Keep sign-in on one domain; setup must say it is permanent.

## 2. Signing keys
- OIDC keys belong to the issuer, so to the installation. SAML certificates: per organization and long-lived, because admins paste them into apps by hand.
- Encrypt with a key ring held outside the database, binding each value to its purpose and row, as [FerrisKey does](https://github.com/ferriskey/ferriskey/blob/main/core/src/infrastructure/secrets_backfill.rs). Refuse to start without it: FerrisKey had to backfill. [authentik's model](https://github.com/goauthentik/authentik/blob/main/authentik/crypto/models.py) keeps the private key as plain text.
- States: next, active, retired. [Publish before signing](https://github.com/zitadel/zitadel/blob/main/apps/docs/content/guides/integrate/login/oidc/webkeys.mdx), and keep retired keys until their tokens expire. A partial unique index allows one active key per issuer and algorithm. Default RS256.

## 3. What offboarding ends
| When | What |
|---|---|
| Same transaction | Membership, its app sessions, refresh tokens and unused codes; front check refuses the next request |
| Within 5 minutes (proposed token life) | Signed access tokens an app checks by itself |
| Only if the app cooperates | The app's own session, by back-channel logout or SCIM |
| By hand | Everything else, listed in the report |

- The browser session survives if other memberships remain.
- Logout is a different operation: the [spec](https://openid.net/specs/openid-connect-backchannel-1_0.html) says offline refresh tokens normally should not be revoked at logout. Offboarding revokes them.
- Send offboarding logout with `sub` and no `sid`, which means all that person's sessions in the app. Retry through `jobs`.
- Find apps to notify through `app_sessions`, not tokens; [authentik notes](https://github.com/goauthentik/authentik/blob/main/authentik/providers/oauth2/signals.py) an app's session usually outlives its token.
- Do not cache lockout or access: FerrisKey's 5 second cache let thousands of code guesses through (GHSA-6rrv-6jqc-x2px).

## 4. Mistakes they paid for
309 advisories since 2023-12-23 across nine servers (Zitadel 97, Keycloak 59, authentik 50, Logto 36). I grouped them by title and read 26 in full, 5 in part.

| Class | Example | Rule and test |
|---|---|---|
| Check missing on one path | Pocket ID GHSA-w6p7-2fxx-4f44: disabled person keeps refreshing | Only `decide_access` can build a token. Test every way in against ended, disabled, no access, rule unmet |
| Organization walls | Zitadel, above | Run every API route as organization B on A's ids |
| Code or token not bound | FerrisKey GHSA-v2hq-9v44-43ff; Pocket ID GHSA-rm8c-2cv8-jwf6 | Swap app, redirect, person, address one at a time; all refused |
| Single use raced | Logto GHSA-2pq4-jqvf-f7qj | `UPDATE ... WHERE used_at IS NULL RETURNING`; 50 parallel tries, one wins |
| Links built from request host | Zitadel GHSA-mwmh-7px9-4c23, then bypass GHSA-qvxq-53gh-64f6 | Use the issuer row; send hostile host headers |
| Front check disagrees with proxy | authentik GHSA-55mc-jpww-xm3p, GHSA-fj56-5763-j8pp | No path exemptions, errors refuse; test behind real Nginx, Caddy, Traefik |
| Front check cookie reused | Rauthy GHSA-c5g2-hw29-h63g | Separate random cookie per app |
| Outside login over-trusted | authentik GHSA-c3m2-jqmq-pvp3 (t), Zitadel GHSA-992q-9gwp-7r79 (t) | Match on their subject, never email; altered, replayed, wrong-audience SAML |
| Second step marked early | Rauthy GHSA-8ch4-7jmc-49fj | Write proofs only after verification; new person, new session |
| Admin climbs | FerrisKey GHSA-rpr6-r33g-3fqr (t) | Nobody grants or resets above their own role |
| Input crashes server | Rauthy GHSA-wx92-7mmw-5x82 | No `panic = "abort"`; lint slicing; size limits; fuzz parsers |

## 5. Crates
FerrisKey has 46 workspace members, yet its [core](https://github.com/ferriskey/ferriskey/blob/main/core/Cargo.toml) depends on most feature crates and one `services.rs` is 374 KB. Splitting crates alone does not separate work.

- `core`: types, `decide_access`, session rules, traits, audit events
- `store`: all SQL and migrations
- `keys`: encryption and signing
- `oidc`, `saml`, `front-check`, `scim`, `signin`, `api`: each depends on `core` (and `keys` to sign), never on each other or `store`; each exports its routes and owns its connection table
- `console`: web code using only the API
- `hallkeep`: wires them together

One agent first builds `core`, `store`, `keys` and one OIDC app end to end. Then work splits. Changes to `core` or migrations go through one owner.

## 6. Event sourcing: no
Zitadel is [leaving it as its source of truth](https://github.com/zitadel/zitadel/issues/9599): stuck projections, stale reads, no database constraints. Events stay for audit and integrations. A primary key would likely have stopped both id takeovers (inference). Write the audit row in the same transaction as the change.

## Not verified
Front check cost with a database read per request; row-level security overhead; Keycloak's schema beyond its organization entity.
