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
| Hostile answers it lets through by itself | 7, all with the right person: six faults in the part that nobody signed, and an empty name | also SHA-1, a rule that leaves the name out of what is signed, a DOCTYPE | the same 7 |
| Altered answers | 13.7 million, 392,000 taken, none that says what nobody signed, no panic | 400 | |
| Time for one | 0.06 to 0.24 ms | 9 ms | 9 ms |
| What it adds | 11 crates, all in our `Cargo.lock` already | `xmlsec1`, libxml2, libxslt: about 3 MB of C that reads what strangers send | the same |

The one that they disagreed on had a broken namespace name outside of the signed part. `xmlsec1` gave up, and what `samael` read was signed.

## Decision

- **`samael`, pinned to `=0.1.0` as in ADR 0009, with its feature `sp` beside `idp`** and without `sha1` and `rsa-1-5`. It checks the signature, and hands over an assertion that it read from the hashed bytes.
- **Who somebody is comes only from what it hands over.** The document as it arrived is read a second time for one purpose, to refuse. No value from that second look is ever used, stored or shown, and **that is what protects.** The look closes the faults that were found, not every one of their kind: a forged assertion under another name, in the details of the status or in `KeyInfo`, can pass it, and does no harm because nobody reads it. **One exception, since 45e-2:** of an answer that was refused, the request that it says it is to finds whom the refusal is told to, and that person's own browser has to be the one that set off with it. Nobody is known by it, and it is not shown.
- **`xmlsec1` does not run in the program. It judges in CI:** for every answer of both sets that `samael` takes, the bytes that `xmlsec1` hashed are the bytes that `samael` read.
- **It is good enough to build with, and not yet to switch on.** That stays with ticket 45's two reviewers, the attacker of ticket 50, and the words "new, not audited" beside the switch. One author wrote it days ago, and nobody outside has audited it.

## Consequences

**The module that uses it has to:**

- **Look at the whole answer once more, and refuse** when anything named `Assertion` or `EncryptedAssertion` in SAML's namespace stands anywhere outside of the one that was read, or that one has another ID; when the answer's address, issuer or request is another than ours; when it says anything but success. `samael` leaves all of that alone when only the assertion is signed. Its `Response::from_xml` counts only what stands directly in the answer, so the counting is ours. An honest server that puts a spare assertion into `Extensions` is turned away too, and we bear that. With this look all 98 are refused, or read as what was signed;
- **rest on what is inside the assertion: recipient, request, audience and issuer.** When only the assertion is signed, whoever carries the answer can rewrite the address, issuer, request and status around it. Comparing those finds mistakes, and stops no attacker;
- refuse a name that is empty or not plain (ticket 45 says what counts as that);
- have a limit of its own, 256 KiB. The largest real answer had 10 KB, and `samael`'s limit is 4 MiB;
- give `samael` the certificates that an admin gave for this login, several while the customer changes theirs, and nothing from the message. `samael` never takes the one that comes along;
- expect one request by its ID (`ExpectedRequest::One`): the one that the answer names, if this login asked it and it still waits. Whether this browser asked it is settled a step later, by the cookie below. `IdpInitiated` is for whoever switches on starting from their side;
- take answers in which only the outer part is signed. Keycloak sends that unless told otherwise, so `require_assertions_signed` stays off;
- **take each assertion once.** `samael` remembers nothing and took the same one twice. The login and the assertion's ID go into `saml_seen` until `replay_until`, in the same transaction as the sign-in;
- write its own errors, since `samael`'s repeat what was sent.

**The cookie stays `Lax`, and the answer takes a step more.** The customer's server sends the answer with a POST from its own site, and a browser leaves a `SameSite=Lax` cookie out of that. Without a cookie nothing shows that the answer belongs to a request of this browser, and an attacker could sign somebody in as the attacker. So:

1. The address for answers takes the POST and checks the answer, without a cookie. Only one that holds is kept, for a few minutes, under a random value.
2. It sends the browser on with a 303 to a page of ours, with that value in the address. There the `Lax` cookie comes along: tried over https in Chromium, Firefox and WebKit. From a hidden frame on a stranger's page it does not.
3. **That page compares the kept answer's request with the one that this browser's cookie names, and refuses when the cookie is missing or names another.** The random value in the address alone signs nobody in. Otherwise somebody could send a victim a link that signs them in as the sender.

- No cookie of ours is `SameSite=None`.
- A waiting sign-in, its cookie too, is named by its request, so two tabs do not end each other.
- It is used up when an answer is taken and by nothing else, so rubbish sent to the address ends nobody's sign-in. The kept answer goes with it.

**CI checks for good, on every change:**

1. Every hostile answer is refused for the reason in `cases.json`, or read as the one thing that was signed. Every good and every real one is taken.
2. The bytes, against `xmlsec1`, as above.
3. Altered answers: none is read as something that nobody signed, and none panics. Every night, and for eight hours before the switch.
4. `cargo deny`, and somebody who reads `samael`'s closed issues before each update.

**And every week a job reads the open issues of `samael`,** and says so when a new one is about reading. `cargo deny` does not replace it: the two known faults in receiving (issues 105 and 106) stood open from November 29 to December 17, 18 days, and no advisory on GitHub or RustSec names them.

**What would change this choice:**

- one case in which `samael` reads other bytes than it hashed. Then this login is switched off, not patched by us;
- a known fault in reading that could let somebody in: this login is switched off until it is mended;
- one that stays open for over 30 days: that is the reason to replace `samael`;
- a second Rust library with several maintainers and an outside audit;
- a customer who has to send encrypted answers. That is decided anew.

## Alternatives considered

- **`xmlsec1` alone, without network and files.** Its age is worth a lot, but it answers another question: whether a signature is good, and not what it stands for. We would have to find the right element ourselves, which is where the mistakes are made, and read it with a second XML reader. It also needs libxml2, which advises against its use on untrusted data, before anybody has shown who they are.
- **Both having to agree.** It would have caught nothing in either set: `xmlsec1` never refused something that `samael` took wrongly. For that it brings the C code back into the one place where strangers send XML. In CI the comparison costs nothing.
- **`saml-rs` 0.12.0.** It never read a forged person either, and looks at the unsigned part by itself. It takes SHA-1 and an answer that names no audience unless told otherwise, and with two signed assertions it picks one. It checks with one XML reader and reads with another, both from the document as it arrived. GitHub lists 26 advisories since November, one of them that a signed assertion could be read differently than it was signed.
- **`xml-sec` 0.11.0.** It gives the hashed bytes back, and they were the same 42 times of 42. But it knows signatures and not SAML, so everything after them would be ours, and it is 295,000 lines by one author since March.
- **A cookie with `SameSite=None; Secure` for this sign-in alone.** It would come with the POST and save the step in between. But in Chromium and Firefox it also comes from a hidden frame on a stranger's page, which can then send rubbish and end a sign-in that waits. It would be our only cookie of that kind.
- **Writing it ourselves.** ADR 0004 rules it out.
- **Leaving customers' SAML out.** They would need something in between that turns it into OpenID Connect. That stays possible for whoever does not want this.
