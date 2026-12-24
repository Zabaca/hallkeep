# 03. Sessions and the one access decision

**Outcome:** the heart: sessions that know what was proven, and one function that says who gets in.

**Read:** ADRs 0004, 0007; research on architecture, sections 2 to 4.

**Owns:** `crates/core`, the wiring of `crates/keys`, their queries in `crates/store`, migration `0002`; refusals R9, R18, R19, R21, R22, R28.

## Build

- **From ticket 03a,** the `keys` crate: wire its ring, signing keys and secrets to their tables. The check value for the ring, rotation called by a timer, and starting without the ring refused, are finished here.
- **Sessions:** cookie hash, new id at each sign-in and each step up, idle and absolute limits from the organization's rules, `session_proofs` written only after a check passed.
- **`decide_access(person, app, session, now)`** returns either a `Granted` value, which only `core` can make and which names the membership, organization, roles and groups, or a `Refused` with one reason: not a member, ended, disabled, no access, a proof is missing (which one), app off. It reads the current rows each time. Whatever issues tokens will take `Granted` by value.
- When a person can open the app through two organizations, the decision says so and asks which one.
- **Roles inside Hallkeep:** owner, admin, auditor (reads everything, changes nothing), member. Permissions are a closed list in `core`; roles are sets of them. Nobody can grant, change or remove a role above their own, and the last owner cannot be removed.
- **Audit events** as a closed list of kinds with typed details; writing one needs the same transaction as the change it records. The actor is a person, an agent, an operator at the machine, or the system.

## Done when

Every reason to refuse has a test through the store with the fixture, and the grant has one for each way (directly, by group, through a served organization). Property tests: no mix of rows grants access to an ended or disabled person. A compile-fail test shows a `Granted` cannot be made outside `core`. No mutant survives in `core`.
