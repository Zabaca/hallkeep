# Reading a customer's signed SAML, tried

> Research from 2026-12-27, by running it. It is evidence, not a decision: the decision is [ADR 0010](../adr/0010-samael-reads-a-customers-signed-saml.md). Versions were true on that date.

**`samael` 0.1.0 never read anything that was not signed: not in 98 hostile answers, not in 13.7 million altered ones.** It leaves the unsigned part around the assertion to whoever calls it. The trial's code was thrown away; the answers stay.

Machine: Apple M3 Ultra, Rust 1.95.0, containers for arm64 Linux. The Mac was busy with other builds, so times are rough.

## 1. The answers

**`tests/saml/hostile`:** `make.py` writes 105 answers, 98 to be refused and 7 to be taken, with `cases.json`, which says for each what is wrong and how it has to end. The script needs Python and openssl and none of the candidates. It writes canonical XML itself, so what is signed is the text as it stands there. The keys are made anew each time and thrown away.

Robin is whom the customer's server signed. Olive is an owner whom nobody signed: whoever reads Olive has been deceived.

| Group | What is in it |
|---|---|
| Wrapping | The eight known ways; the same with one ID twice, with the ID in another spelling or namespace, in `Extensions`, in the details of the status, in `Advice` |
| Signatures that say too little | None; empty; for nothing; for two things; for a file or another site; a rule that leaves the name out; a stylesheet; two lists of what is signed (CVE-2025-29774); a digest in a comment (CVE-2025-29775); the digest of nothing behind a relative namespace and a signature hidden with `xml:xmlns` ([The Fragile Lock](https://portswigger.net/research/the-fragile-lock), 2025) |
| Keys | SHA-1 as signature and as digest; HMAC with the certificate, the public key and nothing as its secret; a stranger's certificate alone, hidden and beside the right one; the key from before; a bare key |
| Names | Comments, CDATA and an instruction inside; an element inside; two; none |
| XML | DOCTYPE six ways; two roots; an attribute twice; a prefix that nobody declared; cut off; wrong names; an encoding that lies; encrypted, alone and beside a signed one |
| Not for here | Audience, address, issuer, request, time, status, version |

**One expectation was loosened after the trial and is strict again:** `wrapped-7`, a forged assertion in `Extensions` before the signed one. The standard lets anything stand there, and all four candidates pass over it to Robin. But an answer with two assertions is refused wherever the second one stands, so this one is too, now for the reason `one-assertion`. Before the first run three slips in the script were mended, found with `xmlsec1`: a name that differed only in capitals, and two digests of the wrong text.

**`tests/saml/sent`:** eight answers from servers that ran here, with the certificate and what each was sent to.

| Server | Setting | Signed | Size |
|---|---|---|---|
| Keycloak 26.8.4 | as it comes | the answer only | 4.2 KB |
| | assertion; both | as named | 4.2 and 6.3 KB |
| SimpleSAMLphp 2.5.6 | as it comes | both | 7.6 KB |
| | name is the address, answer not signed | the assertion | 4.9 KB |
| authentik 2026.11.1 | assertion; both; answer | as named | 6.4, 9.8 and 6.4 KB |

All use RSA with SHA-256 and exclusive canonicalization.

## 2. The candidates against them

| | `samael` 0.1.0 | `saml-rs` 0.12.0 | `xml-sec` 0.11.0 | `xmlsec1` 1.3.9 |
|---|---|---|---|---|
| What it is | SAML, whole | SAML, whole, over `bergshamra` | signatures only | signatures only |
| Read Olive | never | never | never | has no opinion on who is read |
| The 7 good ones | 7 | 7 | 7 | 7 |
| The 8 real ones | 8 | 8 | not tried | 8 |
| Let through against `cases.json` | 7 | 7 | not its task | not its task |
| Bytes the same as `xmlsec1`'s | 41 of 41 | gives none back | 42 of 42 | |

**The 7 of `samael`:** `wrapped-3`, `wrapped-7` and `unsigned-behind` (it reads the signed one and passes over the other), `sent-to-another-address`, `issuer-of-the-answer` and `they-said-no` (all in the part that nobody signed), and `no-name` (signed, and empty). It never looks at the unsigned part, and its documentation says so. Reading the whole answer once more with `Response::from_xml`, only to refuse, settles five of them. It counts only the assertions directly in the answer, so `wrapped-7` needs a count over all elements, which finds a second one there and none in the 7 good and 8 real answers. One line settles the empty name. Then none is left.

**The 7 of `saml-rs`:** `wrapped-7`, SHA-1 twice, no audience, two signed assertions twice (it takes the first), and an empty name. Its settings were left as they come; some of these may be a switch.

`saml-rs` checks the signature with one XML reader and reads the assertion with another, both from the document as it arrived (`src/flow/embedded.rs`).

**The 12 that `xmlsec1` calls good and `samael` refuses:**

- five where the signature it was pointed at stands on the forged element and covers another: `wrapped-2`, `wrapped-5`, `id-twice-by-namespace`, `id-in-two-letters`, `id-in-small-letters`;
- `name-left-out`, `two-references`, `sha1`, `sha1-digest`, `doctype`, `undeclared-prefix`, `another-namespace`. It has no switch for which transforms are allowed.

**The other way round** there is one, `assertion-alone`: a good signature on something that is no answer. `samael` refuses it a step later.

## 3. The same bytes

`samael`'s `verify_and_extract_signed` returns the canonical text that it hashed, and `ServiceProvider` reads the assertion from that text and from nothing else (`samael-crypto`, `verify.rs`; `samael`, `response.rs`). `xmlsec1` shows its bytes with `--verbose --store-references --print-debug`; without `--verbose` it prints nothing.

- **Altered answers:** pieces of all the answers put into each other, exchanged, cut, and small things such as comments, namespaces and IDs strewn in. 13.7 million in two runs of 150 seconds, 392,000 of them taken. Everything read from each was compared with what the signed originals say, not the name alone. **None differed, and none panicked.**
- The first run found 1,059 that seemed to differ. They were Kim, who is the second signed person in `two-signed`, and whom the comparison did not know.
- **400 altered ones that `samael` took, against `xmlsec1`:** the same bytes 399 times. In the last one a namespace name outside of the signed part had got a space, and libxml2 gave up.

**A second reader, as an attacker,** put 132 answers of their own and 100,000 altered ones to `samael`. Nothing was read that was not signed. What they found around it:

- A forged assertion in `StatusDetail`, in a foreign element, in an answer inside the answer or in `KeyInfo` gets past `Response::from_xml`. Robin is read each time.
- No `NameID` and an `EncryptedID` both give no name. Spaces alone, spaces or line breaks around a name, and zero-width characters come through as they are, and so does a name of 250 KB. `attribute()` gives the first of an address that stands there twice.
- Two certificates at once work, and so does an EC key. RSA-PSS is refused. **A certificate whose date has passed is taken.**

## 4. Too large, too deep, twice

| Sent to `samael` | What happened |
|---|---|
| A good answer, 4 KB | Taken, 0.07 ms |
| The same again | **Taken.** It remembers nothing |
| 3 MB of spaces or of a comment outside of the signed part | Taken, 3.4 ms |
| 5 MB, 50 MB | Refused on length, before reading |
| 1,000 and 100,000 nested elements | Refused, deeper than 128 |
| 130,000 elements outside of the signed part | Taken, 7 ms |
| 10,000 attributes; 20,000 namespaces | Refused |
| 1,000 signatures | Refused, over 8, after 4.5 ms |
| Entities in entities | Refused at the DOCTYPE |

`xmlsec1` takes 9 ms for each: 100, one after another in one container, took 0.88 s.

## 5. The projects

| | `samael` | `saml-rs` | `xml-sec` |
|---|---|---|---|
| Since | 2020, this engine since 2026-12-17 | 2026-05-31 | 2026-03-15 |
| Written by | one person, a few helpers | one person | one person |
| Lines of Rust in `src` | 46,000, tests beside the code among them | 119,000 | 295,000 |
| Advisories on GitHub | none, though two faults in receiving were closed in December | 26 since 2026-11-10, 5 of them high | none |
| Audited from outside | says nothing of it | says that it was not | says nothing of it |

`saml-rs`'s many advisories show an author who looks and tells. They also show how much there is to find in a library of this kind in seven weeks.

With `sp` beside `idp`, `samael` brings 11 more crates into the program, for decrypting (`aes-gcm`, `cbc` and what they need). All are in our `Cargo.lock` through others. Without a key to decrypt with, an encrypted answer ends before they run.

## To repeat it

**The set:** `tests/saml/hostile/make.py`. `cases.json` holds the time, the addresses and the request that a judge has to go by.

**`samael`:** `features = ["sp"]`, then

```rust
let sp = ServiceProvider::builder(us, back_to).build_with_idp(EntityDescriptor::from_xml(&metadata)?)?;
let read = sp.parse_xml_response_at(&answer, ExpectedRequest::One(asked), at)?;
```

**`xmlsec1`:** as in [saml-library.md](saml-library.md), with `--verbose --store-references --print-debug`, once for each of the two places. The bytes stand between `== PreDigest data - start buffer:` and `== PreDigest data - end buffer`.

**`saml-rs`:** `IdpDescriptor::from_metadata_xml`, a `PendingAuthnRequest` from a snapshot, `with_clock`, `finish_login`. **`xml-sec`:** the profile `SecureSaml`, which cannot be compiled without the feature `xmldsig-sign`, and `store_pre_digest`.

**The servers,** each in a container with one person, asked by redirect without a signature and answered by POST:

- Keycloak: a realm with three SAML clients; `saml.server.signature` and `saml.assertion.signature` as named, `saml.client.signature` off.
- SimpleSAMLphp: its release archive under `php:8.4-cli`, `exampleauth:UserPass`, and `saml20.sign.response` off for the second.
- authentik: three SAML providers over its API, `sign_assertion` and `sign_response` as named.

## Not checked

- Entra ID, Okta, Google and AD FS as the customer's server. None was signed in to.
- `bergshamra` by itself. `saml-rs` uses it, and `samael` does not.
- Eight hours of altered answers. That belongs to the ticket.
