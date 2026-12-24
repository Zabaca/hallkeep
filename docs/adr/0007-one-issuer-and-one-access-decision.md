# 7. An installation has one issuer, and one function decides every access

Status: accepted, 2026-12-23

## Context

Nine login servers published 309 security advisories in three years. The largest groups are a check missing on one of several paths, something from one organization accepted in another, and links built from an address the visitor sent. See [the research](../research/architecture-from-rivals.md).

## Decision

- **The issuer and the passkey domain are stored, permanent and never read from a request.** They are set once, at setup. Apps and passkeys are tied to them, so changing them later breaks both, and setup says so. Every link Hallkeep makes is built from the stored issuer.
- **`decide_access` in `core` is the only way in.** Every sign-in to an app, code exchange, token refresh, front check and SAML response calls it, and only its answer can be turned into something an app accepts. The types enforce this: what issues a token takes the decision as an argument, and nothing else can construct one.
- **A session records what was proven, how, when and for which organization.** An organization's rules are checked against those proofs when an app is opened, and the person is asked only for what is missing. An organization's outside login proves nothing for another organization, and is not enough to change the person's own sign-in methods.
- **Signed access tokens live for five minutes.** That is how long an app that checks tokens by itself can go on accepting someone who was offboarded.
- **Private keys and other secrets are encrypted** with a key ring kept outside the database, each value bound to its purpose and row. Without the ring the program refuses to start.
- **Lockout and access are never cached.**
- **State is plain tables, with an insert-only audit log written in the same transaction as the change.** No event sourcing: the server known for it is leaving it.

## Consequences

- An access check costs a database read, on front checks one for each request. This is measured before anyone optimizes it.
- A second address (an organization's own domain) is a new issuer row, and existing apps keep theirs.
- Losing the key ring means issuing new keys and re-entering secrets, so the setup has to say to keep it.
