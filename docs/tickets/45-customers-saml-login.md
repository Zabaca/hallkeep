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

## Result of 45b, the reading alone

Built 2026-12-29: `outside` in `crates/saml`, with nothing that calls it yet. Its page (`src/outside.rs`) has the steps and what whoever uses it has to hold. No route, table, page or switch.

**What the rest of 45 has to know**

| | |
|---|---|
| Which request | `Returned::read` takes the posted text and checks all but one thing. `asked()` then names the request, read from the signed part, so a stranger's rubbish never reaches the database. `of(&begun)` gives the `Said`, and takes only the sign-in that was kept: `Login::begin` makes a `Begun`, with the id for the request, and nothing else does but reading a kept one |
| Keeping it for the 303 | Nothing but a checked answer makes a `Said`, so it cannot be stored. Keep the posted text sealed and read it again with the time at which it came |
| Once | The login and `Said::assertion` until `Said::remember_until`: six minutes and a second after it was issued at most, whatever end the answer gives itself |
| The login | Our id and our address are different for each login. `Said::who` names the login, so two organizations that use one server never share a person |
| A certificate past its last day | It goes on counting. SAML uses one only to carry a key, and what counts is whether an admin still trusts that. `Certificate::ends` is for the warning long before, and beside the switch stand the words "Sign-ins go on after this day. Remove the certificate when the other server has a new one" |
| The page for an admin | Say that a NameID which is an email address goes to somebody else with the address |

**Conditions, from its two readers**

- **Somebody is known by the login as well,** never by the issuer and the name alone. The issuer is a text that an admin types beside a certificate of their choice.
- **Whoever changes the issuer or a certificate of a login** can sign in as everybody who is connected through it, so that needs a role that reaches all of them.
- **A limit on how many answers are read at once.** A hundred of the worst together took 1.2 to 1.5 seconds and 327 to 622 MiB.
- **The database compares names letter for letter,** as the crate does.
- **The format of a name is not given out,** so `robin` as an email address and `robin` as a persistent name are one person.

**Decided here**

- **The certificates each stand alone.** Of several in one entry `samael` drops those that may sign others, and SimpleSAMLphp's may.
- **A name that carries a qualifier of another server or another app is refused.** Two people can have one name in two places, and only the qualifier says so.
- **An address given twice is refused** also when one attribute holds two values.
- **What nobody signed may leave things out.** An answer around the signed assertion that names no address, issuer or request is taken, and one that names others is refused.
- **A "no" that nobody signed is told as a "no".** Many servers do not sign it, and it is no fault of the certificate.

**What `cases.json` says and what we say first.** `refuses` is as it was. `says` is new, and differs in 14, and in the real one that SimpleSAMLphp sends as it comes:

| Case | Written before | We say | Why that is true as well |
|---|---|---|---|
| `wrapped-3` | signature | one-assertion | The one that is read is signed well. There is another one |
| `in-advice`, `signature-under-xml-xmlns` | form | signature | Nobody signed the one that stands where it is read |
| `two-signed` | one-assertion | signature | There is no one signature over what the answer says. Our words name the one assertion that has to be there |
| `two-references` | form | signature | A signature has to be over one thing, and this one is over two |
| `another-namespace`, `another-root` | form | signature | What is signed stands in something that is no SAML answer, and nobody signed that |
| `covers-another-site`, `covers-a-file` | signature | algorithm | The list of steps is not one that we take, so nothing is looked up |
| `name-left-out`, `a-program-in-it` | form | algorithm | A rule or a program in the signature is a way of signing that we do not take |
| `void-digest`, `void-signature` | signature | form | A namespace that is no whole address |
| `no-name` | form | name | It is the name that is empty |
| `simplesamlphp-default` | takes | name | Its name is `transient`, another one each time. It has to be set to one that stays |

"certificate" and "signature" are one refusal of ours: telling them apart would ask the certificate in the message.

**A reader tried it with 312 answers of their own,** made and signed by three scripts of theirs, and with four million that a program put together at random from 20 honest ones. Of those 510,688 were taken, and nothing came out of any that was not signed.

**Signatures that name prefixes are taken** (`InclusiveNamespaces`, as OpenSAML and Shibboleth write them): at the reference, at the list of what is signed, at both, for a prefix that is declared outside of the assertion, and for the default namespace. `xmlsec1` takes the five that were made for it. No server in `tests/saml/sent` writes one, so none of a real server is there. The one of the reader's that was refused was made wrong, and `xmlsec1` refuses it too: its list named the default namespace, and its digest was over the text without it.

**Not taken, and honest servers that it meets:** one that signs over the inclusive form of XML, which the refusal names, and an answer in which any attribute holds XML in place of text, such as Shibboleth's `eduPersonTargetedID`. The library reads no such value. The refusal says to leave it out.

**Left:** everything under "What is accepted" that needs a database or a browser, the weekly job, the eight-hour run, and the night run of the fuzzers, which the repository does not have yet for any target.
