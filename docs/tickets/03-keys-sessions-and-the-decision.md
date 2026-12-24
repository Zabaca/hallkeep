# 03. Keys, sessions and the one access decision

**Outcome:** the heart: secrets that open only where they belong, sessions that know what was proven, and one function that says who gets in.

**Read:** ADRs 0004, 0007; research on architecture, sections 2 to 4.

**Owns:** `crates/keys`, `crates/core`, their queries in `crates/store`; refusals R9, R18, R19, R21, R22, R28, R29.

## Build

- **Key ring:** read from a file or a variable, several keys with ids, newest encrypts, any opens. `hallkeep key-ring new` writes one. AES-256-GCM or XChaCha20-Poly1305 from the chosen library, with the purpose and the row's id bound in, so a value moved to another row does not open. Wrong or missing ring: refuse to start, and say what to do. The database remembers a check value, so a wrong ring is noticed at once.
- **Signing keys** for the issuer: states next, active, retired; published before use; retired ones published until what they signed has expired; RS256 by default and ES256; rotation as a function a timer calls. Private keys encrypted, zeroized, never in `Debug` output.
- **Tokens and codes** in general: random, 256 bits, stored as a hash, a readable prefix by kind (`hk_key_...`) so a leaked one can be recognised by scanners.
- **Sessions:** cookie hash, new id at each sign-in and each step up, idle and absolute limits from the organization's rules, `session_proofs` written only after a check passed.
- **`decide_access(person, app, session, now)`** returns either a `Granted` value, which only `core` can make and which names the membership, organization, roles and groups, or a `Refused` with one reason: not a member, ended, disabled, no access, a proof is missing (which one), app off. It reads the current rows each time. Whatever issues tokens will take `Granted` by value.
- When a person can open the app through two organizations, the decision says so and asks which one.
- **Roles inside Hallkeep:** owner, admin, auditor (reads everything, changes nothing), member. Permissions are a closed list in `core`; roles are sets of them. Nobody can grant, change or remove a role above their own, and the last owner cannot be removed.
- **Audit events** as a closed list of kinds with typed details; writing one needs the same transaction as the change it records. The actor is a person, an agent, an operator at the machine, or the system.

## Done when

Every reason to refuse has a test through the store with the fixture, and the grant has one for each way (directly, by group, through a served organization). Property tests: no mix of rows grants access to an ended or disabled person. A compile-fail test shows a `Granted` cannot be made outside `core`. A secret printed with `{:?}` shows nothing. No mutant survives in `core`.
