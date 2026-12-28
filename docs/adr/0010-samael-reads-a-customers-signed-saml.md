# 10. `samael` reads a customer's signed SAML, and `xmlsec1` judges it in CI

Status: accepted, 2026-12-27

## Context

In a customer's own SAML login (ticket 45), a signed XML document from outside says who somebody is. ADR 0009 left open what checks it, because `samael` was judged there only for making signatures. This is where login servers have been broken most often, nearly always the same way: the signature is good, and the program reads something else than what it covers.

So one thing decides: **what is read is what was signed, the very same bytes.**

The hostile answers were written and committed before the receiving code of any candidate was opened. There are 98, and 7 good ones, in `tests/saml/hostile`. Then 8 answers were taken from a running Keycloak, SimpleSAMLphp and authentik (`tests/saml/sent`). What was measured on 2026-12-27 (details in [the research](../research/reading-signed-xml.md)):

| | `samael` 0.1.0 | `xmlsec1` 1.3.9 in a process | Both having to agree |
|---|---|---|---|
| Read somebody whom nobody signed | never | in 5 of the 98 it calls the signature good, and it stands on the forged element | never |
| What it gives back | the bytes it hashed, as text, and an assertion read from them alone | yes or no. The bytes only inside a page of debugging output | the bytes, compared |
| The same bytes as the other | 41 of 41 in the set, 399 of 400 altered ones, 8 of 8 real ones | | |
| Hostile answers it lets through by itself | 6, all with the right person: five faults in the part that nobody signed, and an empty name | also SHA-1, a rule that leaves the name out of what is signed, a DOCTYPE | the same 6 |
| Altered answers | 13.7 million, 392,000 taken, none that says what nobody signed, no panic | 400 | |
| Time for one | 0.06 to 0.24 ms | 9 ms | 9 ms |
| What it adds | 11 crates, all in our `Cargo.lock` already | `xmlsec1`, libxml2, libxslt: about 3 MB of C that reads what strangers send | the same |

The one that they disagreed on had a broken namespace name outside of the signed part. `xmlsec1` gave up, and what `samael` read was signed.

## Decision

- **`samael`, pinned to `=0.1.0` as in ADR 0009, with its feature `sp` beside `idp`** and without `sha1` and `rsa-1-5`. It checks the signature, and hands over an assertion that it read from the hashed bytes.
- **Who somebody is comes only from what it hands over.** The document as it arrived is read a second time for one purpose, to refuse. No value from that second look is used, stored or shown.
- **`xmlsec1` does not run in the program. It judges in CI:** for every answer of both sets that `samael` takes, the bytes that `xmlsec1` hashed are the bytes that `samael` read.
- **It is good enough to build with, and not yet to switch on.** That stays with ticket 45's two reviewers, the attacker of ticket 50, and the words "new, not audited" beside the switch. One author wrote it days ago, and nobody outside has audited it.

## Consequences

**The module that uses it has to:**

- **Look at the whole answer once more, and refuse** when it does not hold exactly one assertion, or that one has another ID than the one that was read; when its address, issuer or request is another than ours; when it says anything but success. `samael` leaves all of that alone when only the assertion is signed, because nobody signed it. With this look all 98 are refused, or read as what was signed.
- refuse an empty name;
- have a limit of its own, 256 KiB. The largest real answer had 10 KB, and `samael`'s limit is 4 MiB;
- give `samael` the certificates that an admin gave for this login, several while the customer changes theirs, and nothing from the message. `samael` never takes the one that comes along;
- expect one request by its ID (`ExpectedRequest::One`), the one that this browser made. `IdpInitiated` is for whoever switches on starting from their side;
- take answers in which only the outer part is signed. Keycloak sends that unless told otherwise, so `require_assertions_signed` stays off;
- **take each assertion once.** `samael` remembers nothing and took the same one twice. The login and the assertion's ID go into `saml_seen` until `replay_until`, in the same transaction as the sign-in;
- write its own errors, since `samael`'s repeat what was sent.

**The cookie, an exception.** The customer's server sends the answer with a POST from its own site. All our cookies are `SameSite=Lax`, and a browser leaves those out of such a POST. Without a cookie nothing shows that the answer belongs to a request of this browser, and an attacker could sign somebody in as the attacker. So this sign-in, and it alone, has a cookie with `SameSite=None; Secure`:

- a name of its own with `__Host-`, `HttpOnly`, ten minutes, a random value that says nothing;
- it finds the one request that waits for its answer, and is used up with it, whether the answer is taken or not;
- only the address that takes these answers reads it. It is no session: nobody is signed in by it, and no other form accepts it as proof of where a request came from;
- `None` needs `Secure`, so an installation without https cannot switch this login on, and the switch says so.

The session that follows is set as always, `Lax`.

**CI checks for good, on every change:**

1. Every hostile answer is refused for the reason in `cases.json`, or read as the one thing that was signed. Every good and every real one is taken.
2. The bytes, against `xmlsec1`, as above.
3. Altered answers: none is read as something that nobody signed, and none panics. Every night, and for eight hours before the switch.
4. `cargo deny`, and a person who reads `samael`'s closed issues before each update. Its two known faults, of November 29, were both in receiving.

**What would change this choice:**

- one case in which `samael` reads other bytes than it hashed. Then this login is switched off, not patched by us;
- a fault in receiving that stays open for a week once it is known;
- a second Rust library with several maintainers and an outside audit;
- a customer who has to send encrypted answers. That is decided anew.

## Alternatives considered

- **`xmlsec1` alone, without network and files.** Its age is worth a lot, but it answers another question: whether a signature is good, and not what it stands for. We would have to find the right element ourselves, which is where the mistakes are made, and read it with a second XML reader. It also needs libxml2, which advises against its use on untrusted data, before anybody has shown who they are.
- **Both having to agree.** It would have caught nothing in either set: `xmlsec1` never refused something that `samael` took wrongly. For that it brings the C code back into the one place where strangers send XML. In CI the comparison costs nothing.
- **`saml-rs` 0.12.0.** It never read a forged person either, and looks at the unsigned part by itself. It takes SHA-1 and an answer that names no audience unless told otherwise, and with two signed assertions it picks one. It checks with one XML reader and reads with another, both from the document as it arrived. GitHub lists 26 advisories since November, one of them that a signed assertion could be read differently than it was signed.
- **`xml-sec` 0.11.0.** It gives the hashed bytes back, and they were the same 42 times of 42. But it knows signatures and not SAML, so everything after them would be ours, and it is 295,000 lines by one author since March.
- **Writing it ourselves.** ADR 0004 rules it out.
- **Leaving customers' SAML out.** They would need something in between that turns it into OpenID Connect. That stays possible for whoever does not want this.
