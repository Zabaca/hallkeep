# What must be refused

Each row has at least one test that fails if the refusal is removed. The builder who covers a row writes the test's name in it. A row without a name is not done. Where the rows come from: [docs/research/proving-it.md](research/proving-it.md).

Tests run against a fixture of two organizations with a person in both. Every API route is run as organization B on organization A's ids.

| # | Must be refused | Test |
|---|---|---|
| R1 | Redirect address that is not an exact match, including `user@host` and `//host` tricks | |
| R2 | Any redirect to an unregistered address, also on an error or `prompt=none` | |
| R3 | Code used twice (its tokens end too), expired, from another app | |
| R4 | Code sent with another redirect address | |
| R5 | `code_verifier` when no challenge was sent; a missing or wrong one when it was; PKCE `plain` | |
| R6 | A response without `iss` | |
| R7 | Refresh token replayed (its family ends), from another app, or after access ended | |
| R8 | 307 after a password post; a sign-in page inside a frame | |
| R9 | Session id unchanged after sign-in; a session alive after offboarding | |
| R10 | A pending second step moved to another person | |
| R11 | An outside login finished in another browser | |
| R12 | Linking by an unverified email; matching on anything but issuer and subject | |
| R13 | A different answer or time for people who do not exist | |
| R14 | A link built from `Host` or `X-Forwarded-Host` | |
| R15 | Front check: original address or identity headers sent by the visitor, a malformed cookie, path tricks | |
| R16 | A front check's cookie used as a session, or at another app | |
| R17 | Any id from another organization, on every route, and creating with a chosen id | In the store: `walls::no_scope_reaches_the_rows_of_another`, `walls::the_walls_hold_for_a_login_that_owns_the_tables`, `walls::a_table_without_walls_is_noticed`, `walls::a_policy_that_forgets_the_organization_is_noticed`, `groups::a_query_refuses_another_organizations_id_without_the_walls`. The routes: ticket 05 |
| R18 | A one-time thing used by more than one of 50 parallel tries | Codes: `scope::of_50_uses_of_a_code_at_once_one_wins` |
| R19 | Granting, changing or removing a role above one's own | |
| R20 | Input that makes the program panic or hold unbounded memory | |
| R21 | A person who is disabled, ended or without access, by every way in | |
| R22 | A sign-in that lacks a proof the organization requires, or has it only from another organization | |
| R23 | A write to the API from another site, using the console's session | |
| R24 | Passkey: replayed, wrong origin, another person's, missing user verification, bad signature | |
| R25 | Too many tries at a password or code, spread over connections and program copies | |
| R26 | An agent's risky change without approval; an agent approving, or turning approval off | |
| R27 | Applying a plan after what it read has changed; a plan from another organization | |
| R28 | Starting without the key ring, with the wrong one, or with a database role that skips row security | The role: `setup::a_role_that_skips_the_walls_is_refused_before_anything_is_changed`, `setup::a_superuser_works_as_the_role_without_its_powers`, `setup::a_role_that_skips_the_walls_is_told_how_to_stop`. The key ring: ticket 03 |
| R29 | A value encrypted for one row or purpose, opened as another | `keys`: `a_sealed_value_moved_elsewhere_does_not_open`, `a_sealed_value_with_any_bit_flipped_does_not_open`, `another_ring_does_not_open_a_sealed_value`, `a_private_key_opens_only_in_its_own_row` |
