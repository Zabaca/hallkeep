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
