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

## Result

Built 2026-12-23. `Store::open` sets a database up and refuses a role that skips the walls. Queries run through `store.in_organization(id, ...)`, `as_person`, `joining` or `system(purpose, ...)`, and there is no other way to a connection. `hallkeep migrate` does the setup alone. `store::testing::Fixture` is the two organizations.

**Who reads what.** The whole table is in `crates/store/src/walls.rs` (`WHO_MAY`) and is compared with what the database lets through, for every table, scope and kind of statement. In short:

| Scope | Sees |
|---|---|
| `in_organization` | Its own rows. Not `people`, `person_emails`, `passkeys`, `passwords`, `second_steps`, `sessions` or `session_proofs`, also not of its members |
| `as_person` | The person's own record, sign-in methods and sessions, and through memberships that have not ended: the organization, their groups, roles and access, and the apps open to it. An ended membership shows only itself and what was signed in with it |
| `joining` | Both of these, for one organization and one person. The only scope that can create a membership, or begin an ended one again |
| `system(purpose)` | One of eleven purposes, each with the few tables it needs, nearly all read only |

**Where two organizations can meet, and what was done**

- *A person in both:* each has a membership with its own name and address. The database refuses an organization that makes somebody its member alone, or turns a membership into another person's.
- *An app opened to another organization:* the other one reads the app, its roles and the one row that says so. Access there can only be given for an app that is open to it, and closing the app removes it.
- *"Already taken":* unique keys include the organization, except for ids and hashes that Hallkeep makes at random, a verified address, a passkey, and an organization's short name. A test lists them. Error texts from Postgres, which hold the row, are never kept or logged.
- *Foreign keys* are checked behind the walls, so they include the organization. A test lists the one exception.
- *A role in an app called "owner"* cannot be held as the role inside Hallkeep.
- *Sequences:* none, and a test keeps it so. *Functions with raised rights:* one, `purge_audit_log`, which takes no argument and works on the scope it is called in.

**Checked**

| | |
|---|---|
| Tests in `store` | 58, on Postgres 16, 17 and 18. 15 is refused with a message |
| PgBouncer 1.26 in transaction mode, two connections to Postgres | three programs starting at once on an empty database, and 50 uses of a code at once |
| Setup of an empty database | 0.27 s for the whole program |
| Walls broken on purpose (no policy, an open one, one that checks only reads, a view) | all noticed |
| By hand with `psql` as a login with `CREATEROLE` on a new Postgres 17 | `hallkeep_app` is made and used; no scope sees 0 rows; changing the log or turning the walls off is refused |
| A transaction with one query | 5 round trips where the bare query has 1. Measured at 3.0 ms and 0.5 ms on a busy Mac through a container's port, so only the proportion means anything |

**Decided here**

- *The role and the scope are set by the same message that begins each transaction,* and only for it. They are also set on each new connection, so a statement outside a transaction finds nothing. What a connection was left with does not matter, which is tested by leaving it with the worst.
- *A login that may not make roles and cannot switch works as itself,* if it is neither a superuser nor has `BYPASSRLS`. That is the common "one login that owns one database". The walls hold for it (the same tests run that way), and triggers keep the audit log and the issuer from changing. It is weaker in one way: whoever could run any SQL as it could turn the walls off, since it owns the tables.
- *What is done in a transaction is done again when the connection is lost,* for up to ten seconds, from the start. Only a connection lost while saving is not tried again, because it may have been saved: that is another error (`database_interrupted`).
- *A failed statement that the code passes over* makes saving fail. Postgres would roll back and say nothing.
- *The audit log* is kept 400 days, or 30 to 3660 as the organization says, and the database refuses to remove younger entries even for a superuser.
- *Rules that hold for a superuser too:* an issuer and the id an app knows a person by never change, and memberships and organizations are not removed.
- *A sealed value has no column for its ring key,* because ticket 03a's sealed values name it themselves.
- *Postgres 16 or later.* Since migration 0025 it is 18 or later.

**Left, for later tickets**

- Tables no ticket of this stage listed and that will be needed: 04 needs setup links, the state between a passkey's two steps, and the pending request; 05 needs `version` on what it changes, and idempotency keys. Each comes with its own migration, policies and fixture rows, or the tests fail.
- `core` has all ids, and records only for groups, which are the example of a query. The rest come with their queries.
- `PersonId` cannot be turned into JSON, so that no answer shows two organizations the same id. The API uses the membership's.
- An owner can open an app to any organization whose id it knows, without asking it. Ticket 42 should ask.
- Two installations whose logins are both superusers, on one Postgres server, share `hallkeep_app`. A login that could switch to it could read both. Separate servers, or a login each that owns its database, avoid it.
- A query on a connection that hangs without breaking waits as long as the network does. The request's time limit (ticket 04) has to end it.
- `sessions`, `keys` and `invitations` cannot be made to last longer either. Whoever needs that makes a new one.

## Changed after two reviews, 2026-12-24

**Two holes, both in a person's own scope**

- Someone only in B could write a sign-in proof for A: the policy looked at the person and not at the organization.
- Someone whose membership in A had ended could move their own codes and tokens into A, and take back that they were used, revoked or ended. Now a trigger on every table (`one_way`) holds for everybody, a superuser too: rows do not change owner, what was used or ended stays so, and nothing is made to last longer.
- The walls test had missed the first because it only tried copies of A's rows, which were refused for their person already. It now also tries the attacker's own rows with only the organization changed, in every scope. Cutting the organization out of any of seven policies turns it red, `person_writes ON audit_log` among them.

**Also changed in the schema**

- Ending a membership takes its roles, groups and direct access in the same transaction, and an ended one can be given none. It begins again only in the `joining` scope, with nothing.
- Jobs outlive the app they are about, so `data` has to hold all that the work needs. A job's key counts while it waits. A job may have no organization: a person's scope can queue one about that person (with `ON CONFLICT DO NOTHING` and no `RETURNING`, since it cannot read them), and the purpose `jobs` one about nobody. Only `jobs` reads them.
- `app_sessions` keep `auth_time` and `methods`. The tokens of one app session are one family, so `refresh_tokens.family` is gone.
- `agents` are apart from their `keys`, and the audit log names the agent.
- A used code is kept until no refresh token of its app session works and it has been expired for an hour. Upkeep can remove no other.

**Setup and time limits**

- Setup is one transaction: all of it is done or nothing. Copies that start meanwhile wait up to a minute and then say so (`database_locked`).
- In every transaction a lock is waited for up to 4 s, and Postgres ends one that does nothing for 5 s. So work in a transaction must not wait for anything slow, such as another server.
- New messages: `hallkeep_app` with `BYPASSRLS` (what to run), a schema that belongs to another role (`database_schema_of_another`), a newer schema also for a login that was only granted the role, all connections in use (`database_busy`). A zero byte in a text is the caller's mistake (`value_not_allowed`).

**For whoever builds on this**

- `memberships.address` is only what the organization wrote. It must never be sent to an app as a verified address: an admin could write anyone's.
- **Backups.** `pg_dump` needs a superuser or a login with `BYPASSRLS`. As the tables' owner it stops with an error. With `--enable-row-security` it ends with exit code 0 and a file with none of the rows. Both were tried on Postgres 17.
