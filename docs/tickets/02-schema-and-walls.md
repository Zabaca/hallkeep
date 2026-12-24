# 02. Schema and the walls between organizations

**Outcome:** the tables stages 1 and 2 stand on, and a store in which reading another organization's row is refused twice: by the query and by the database.

**Read:** ADRs 0002, 0003, 0007; `docs/research/architecture-from-rivals.md` sections 1 and 4; the row security part of `docs/research/libraries.md`.

**Owns:** `crates/store`, the id and record types in `crates/core`, `docs/refusals.md` rows R17, R28 (role part).

## Build

- **Migrations** run by the program itself at start (safe when several copies start at once) and by `hallkeep migrate`. Tables as in the research: organizations, issuers, people, person_emails, memberships, invitations, groups, group_members, roles, membership_roles, apps, app_organizations, subjects, oidc_connections, access, passkeys, passwords, second_steps, sessions, session_proofs, app_sessions, auth_codes, refresh_tokens, signing_keys, keys (for agents and scripts), audit_log, jobs. Leave SAML, front check and outside logins to their stages.
- Everything an organization owns has `organization_id NOT NULL`, and foreign keys between such tables include it, so a row cannot point into another organization. Ids are UUIDv7 made by the server; the types make it impossible to pass in one from a request when creating. A caller's own id goes in `external_id`.
- Constraints carry the rules that can be constraints: verified address unique by lowercase; one active signing key per issuer and algorithm; `access` names exactly one of a membership or a group; one membership per person and organization, ended and not deleted; what may be used once has `used_at`.
- `audit_log` accepts inserts only: the program's role has no right to change or delete, except through one function that removes rows older than the organization's retention.
- **Row level security, forced, on every table with `organization_id`.** Queries run only through a transaction opened for a scope, set with `set_config(..., true)`:
  - `organization(id)`: rows of that organization;
  - `person(id)`: that person's own memberships and what hangs on them, for sign-in and their own page;
  - `system(reason)`: named, few, easy to grep, for work that has to find the organization first (an app by its client id, the jobs worker).
  With no scope set, every table returns nothing.
- **The role.** Setup is usually done with a database superuser, which skips row security. So migrations create a `hallkeep_app` role without login where they can, and every pooled connection switches to it. At start the program checks the role it ends up with and refuses to run if it is a superuser or can bypass row security, saying how to fix it. Prove that a pooled connection cannot come back with another scope or role.
- Lost connections: a query that fails because the database went away for up to ten seconds is retried when it is safe to, and otherwise returns an error that says to try again.
- Constraint errors become our own errors and never show another organization's data.
- **The fixture** (`store::testing`, behind a feature): organizations A and B, one person in both, one in each, an ended member, an admin and a member in each, a group and an app in each. Every later ticket tests with it.

## Done when

A test lists all tables from the database's own catalog and, for each one with `organization_id`, shows that scope B cannot read, insert, change or delete A's rows and that no scope sees nothing. A new table without a policy fails that test. Also tested: two copies migrating at once; 50 parallel uses of a one-time row, one wins; a superuser URL works through the role switch; a role with `BYPASSRLS` that cannot switch is refused.
