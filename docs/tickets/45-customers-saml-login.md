# 45. A customer's own SAML login

**Outcome:** a large customer's people sign in to an app through their own company's SAML server. This is where login servers have been broken most often.

**Read:** ADR 0009, results of 32 and 44, `docs/research/proving-it.md` section 2.

**Owns:** `crates/saml`'s receiving side, its modules; new rows in `docs/refusals.md`; an ADR.

## Build

- **First the decision, by trying it** as ticket 30 did: `samael` as it stands then, `xmlsec1` in a process of its own that has no network and no files, or both having to agree. An ADR with the numbers. If none is good enough, this ticket ends there and says so to the owner.
- **What is accepted:** one assertion, signed, by the certificate that an admin gave and never one from the message; what is read is what was signed, the very same bytes; audience, address, times, an answer to a request that this browser made (starting from their side is off, and its risk is named where it is switched on); each assertion once.
- Matching, linking and what it proves are 44's, unchanged.
- **Refused, each with a test:** the eight known ways of wrapping a signature, comments in a name, two assertions, an unsigned one beside a signed one, SHA-1, another customer's certificate, an old one, replays, DOCTYPE, too large, an encrypted one.
- Two reviewers and an attacker (50) before it can be switched on, and "new, not audited" beside the switch until an audit.

## Done when

Whole sign-ins from Keycloak, SimpleSAMLphp and authentik as the customer's server. A fuzz run of eight hours finds nothing. A set of hostile answers, kept in the repository, is refused one by one with the right reason.

## Result of 45a, the decision

[ADR 0010](../adr/0010-samael-reads-a-customers-signed-saml.md): `samael` `=0.1.0` reads, `xmlsec1` judges it in CI and does not run in the program. Good enough to build with; the switch still waits for the two reviewers and 50. The numbers are in [the research](../research/reading-signed-xml.md).

- **The answers are there:** `tests/saml/hostile` (98 to refuse, 7 to take, made by `make.py`) and `tests/saml/sent` (8 from Keycloak, SimpleSAMLphp and authentik). Each has a `cases.json` with what a judge has to go by. No test uses them yet; that is the building's first step.
- **What the building must not forget:** `samael` passes over everything that nobody signed. The second look at the whole answer, which may only refuse, is ours, and so is taking each assertion once. No value from that look is used: that is what holds, not the look.
- **The browser:** the cookie stays `Lax`. The POST is checked, the answer that holds is kept briefly under a random value, a 303 leads to a page of ours, and the request is compared there. The ADR has the steps.
- **The weekly job** that reads `samael`'s open issues, and when this login is switched off for one, is in the ADR too.

**More to refuse, each with a test:**

- After the 303: no cookie; a cookie that names another request; the address with the random value opened in another browser; the same address a second time. The value alone signs nobody in.
- Rubbish or a refused answer sent to the address leaves the waiting sign-in as it was, and a second tab does not end the first one's.
- A name that is empty or not plain: no `NameID`, an `EncryptedID`, an empty one, only spaces, spaces or line breaks around it, a zero-width character in it.
- A name of the kind `transient`, which is another one each time.
- A name over the longest length. One of 250 KB came through `samael`.
- The attribute that holds the address, given twice. `samael`'s `attribute()` takes the first.
- RSA-PSS. EC keys work, and so do two certificates at once.

**To settle in words:**

- **A certificate past its date is taken by `samael`,** so ours says what happens then: the owner of the login is warned long before, and whether it goes on after that day is a rule in words, here and beside the switch.
- An answer that nobody asked for names no request, so it cannot pass the comparison after the 303. Whoever builds "starting from their side" says what stands in its place, or leaves it out.
