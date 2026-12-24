# 44. Outside logins: Google, GitHub, any OpenID Connect

**Outcome:** people come in with a login they have, and it proves exactly what it proves and no more.

**Read:** ADRs 0002, 0007; RFC 9700; `docs/research/architecture-from-rivals.md` section 4.

**Owns:** `crates/outside`, its modules in `signin`, `store`, `api`, `console`; refusals R11, R12, R22.

## Build

- **An outside login belongs to one organization,** or to an app for its sign-ups. Google and GitHub ready made; any other by its address, its document read by the client of 31 and checked (issuer, addresses, algorithms).
- **Matched on their issuer and subject alone.** An address, even one they say is verified, links nothing by itself: someone who is here already proves that they are, once, and then it is linked. An organization's own login may bring in people of a domain that it has proven (42), as members of that organization only.
- **State, nonce, PKCE, `iss`, audience, the browser that began it:** each is checked, each has a test that swaps it. Finishing in another browser is refused. Their tokens are used once and not kept.
- **What it proves** counts for that organization alone, and never for changing the person's own ways in. A second step they did counts only if the organization says that it trusts this login for it.
- **Their server is away, or says no:** a page that says whose fault it is and offers another way.
- Trying it before it is switched on: what came, how it would be read, who it would be.
- A rule that all must come through the outside login leaves the owners another way in, by name.

## Done when

A whole sign-in against a second Hallkeep, a Keycloak and a server made to lie in each of twenty ways. GitHub and Google are built to their published pages and marked "not signed in to" until someone has.
