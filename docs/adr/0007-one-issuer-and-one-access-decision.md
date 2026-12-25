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
- **Three more doors work the same way:** `decide_inside` for a person in an organization's console or API, `decide_key` for an agent, and `decide_fully_signed_in` for a person who changes how they sign in. What they may do is a closed list of permissions, and each role is a set of them.
- **Time limits belong to the organization too.** Each has its own for how long a sign-in counts and how long someone may be away. A session therefore remembers its longest time away, and each proof takes that along into the session that replaces it. Otherwise coming back to a patient organization, or proving something to it, would make a stale session fresh for a strict one.
- **Someone with access through two organizations is asked which one,** also when only one of them would let them in without another proof. What is asked does not depend on what happens to be proven.
- **That a session is over comes before every other reason,** so an old cookie learns nothing about its person.
- **An outside login tells its organization nothing of the others.** Whoever runs it can sign in as anyone it has. In a session that holds no other sign-in, every other organization gets one answer, "sign in another way", which names nothing and goes into no organization's log, whether or not the person belongs there. It is no choice either, and its rules do not lengthen the session.
- **Changing how someone signs in takes a whole sign-in of their own:** what they proved by means of their own has to be enough for each of their organizations that accepts any such means, and for the usual rules when none does. So a password without its second step is not enough, and one organization's lighter rules open no way into another. The usual rule stands in for one that nobody can meet, and where it cannot be known which sign-in an organization wants, it takes a passkey. An invitation or a recovery, for someone who has nothing yet, checks its own proof instead.
- **Rules that cannot be read shut the organization whose rules they are,** and none of its people's others.
- **An organization does not see a person's sign-ins to Hallkeep,** only its apps and console being opened. The first would show it when its people are busy elsewhere. An operator can see them.
- **Whoever acts is looked at again when they change something,** in the transaction of the change: the organization, their membership and role, and that their session or key has not ended and they are not disabled. For a change to who holds which role, other such changes in the organization are held back meanwhile. So two owners cannot remove each other at once. A disabled owner does not count as the one who stays, so an owner who is refused can work out that another is disabled.

## Amended 2026-12-24: what is remembered of limits on tries

"Lockout and access are never cached" holds for access without exception. Of the limits on tries (ticket 10b) each copy of the program remembers one thing, because asking the database about each of a million refusals would be the way to make Hallkeep slow:

- **That something has to wait,** for ten seconds at most. So someone whom another copy has let off meanwhile can be told to wait for up to ten seconds more. That something may be tried is asked of the database each time.
- **A secret that Hallkeep made is not among it:** a key, the secret of an app, the key of a proxy. Nobody guesses one, so it is looked at first, each time, and only a wrong one is counted (amended 2026-12-25). So a right one is never held back by what others send from the same address.
