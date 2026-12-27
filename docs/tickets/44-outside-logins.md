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

## 44a. The crate alone, ahead of the rest (2026-12-27)

As 32a and 33a did: `crates/outside`, which nothing uses yet, with no page, table or route. **Owns:** that folder, `tests/outside` for its servers, its line in `crates/hallkeep/tests/dependencies.rs`.

- **It never reaches the network itself.** What it wants to ask it gives as a request, and the program's one client (`crates/hallkeep/src/outgoing.rs`) sends it, as in `scim`. What comes back is outside input: sizes, depth, time and count of keys have limits.
- **Steps:** a login's settings read and judged; the address to send the browser to, with state, nonce, PKCE (S256) and what to keep meanwhile, bound to the browser that began it; what came back judged (state, `iss` of RFC 9207, code or their error); the token request; the ID token judged (signature by keys of their document, algorithm from a list of ours and never from the token, issuer, audience, `azp`, nonce, times with a small allowance, `auth_time` and `acr` where asked); what was proven, as a value.
- **What it gives** is an issuer, a subject and claims marked as theirs. An address that they call verified is only a claim of theirs: the type makes it hard to take it for one of ours.
- **Google and GitHub ready made.** GitHub is no OpenID Connect: its own steps, the numeric id as the subject and never the login name, addresses from their own call.
- **A server that lies in each of twenty ways,** and a real one: a second Hallkeep, and a Keycloak in a container. Not signed in to Google or GitHub: marked so.
- Refusals are listed for `docs/refusals.md` under R11, R12 and R22, with the test beside each.

**The shape, approved 2026-12-27 (PR 114).** What 40 and 44 have to hold to from it:

- **Each login has a return address of its own**, never shared. Where a server does not say who it is when it sends somebody back, that address is all that tells two servers apart.
- Somebody is known again by issuer and subject of that login. An address of theirs is a claim, and its type cannot be compared with ours.
- What was begun is taken out as it is looked up, counts ten minutes, and is bound to the browser. The browser is sent off with 303, and the page that receives it back sends no referrer.
- When only the call for name and address fails, whoever is known here gets in; a first sign-in stops and says why. At GitHub that call is the sign-in.
- A login can be limited to one company's domain at Google, judged by the signed token. Microsoft's shared addresses are refused at set-up.
