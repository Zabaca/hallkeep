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
- **What the building must not forget:** `samael` passes over everything that nobody signed. The second look at the whole answer, which may only refuse, is ours, and so is taking each assertion once.
- **The cookie** with `SameSite=None` is in the ADR, with its limits. It has not been in a browser yet.
- Left to try: two certificates at once, one whose date has passed, keys other than RSA.
