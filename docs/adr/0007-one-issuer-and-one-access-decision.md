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

## Amended 2026-12-24: how the decision is asked, and what counts for whom

- **The decision reads its own rows.** `decide_access` takes ids and asks the store for everything, from one moment, each time. A caller cannot hand in what it read earlier and cannot skip a check. The store reports what it found and judges nothing. Only `store` may implement what the decision reads through, and a test holds that.
- **What an app was given earlier is asked about with `decide_again`:** a code, an access token, a refresh token. It reads the person, the membership, the access and the app like `decide_access`, and takes what was proven from the sign-in to the app, which keeps when and how the person signed in. The browser's session may be gone by then. So signing out of Hallkeep ends no refresh token by itself, and the organization's longest time for a sign-in does. How long someone has been away cannot be told from an app that renews on its own, so that limit does not count here.
- **Only the latest way in counts.** When what was proven satisfies the rules in several ways, the sign-in to the app keeps the latest of them, and nothing older than it. So one time is true of all that is kept, and a new proof makes no old one younger.
- **Two more doors work the same way:** `decide_inside` for a person in an organization's console or API, and `decide_key` for an agent. What they may do is a closed list of permissions, and each role is a set of them.
- **Time limits belong to the organization too.** Each has its own for how long a sign-in counts and how long someone may be away. A session therefore remembers its longest time away, and each proof takes that along into the session that replaces it. Otherwise coming back to a patient organization, or proving something to it, would make a stale session fresh for a strict one.
- **Someone with access through two organizations is asked which one,** also when only one of them would let them in without another proof. What is asked does not depend on what happens to be proven.
- **That a session is over comes before every other reason,** so an old cookie learns nothing about its person.
- **An organization does not see a person's sign-ins to Hallkeep,** only its apps and console being opened. The first would show it when its people are busy elsewhere. An operator can see them.
- **A role is judged when it is used to change another's,** from rows read in the same transaction, with other such changes in the organization held back. So two owners cannot remove each other at once.
