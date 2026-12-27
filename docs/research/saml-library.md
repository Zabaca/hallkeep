# The SAML library, tried

> Research from 2026-12-24, by running it. It is evidence, not a decision: the decision is [ADR 0009](../adr/0009-samael-makes-and-reads-saml.md). Versions were true on that date.

**`samael` 0.1.0 signs correctly and reads hostile requests safely. The doubt is its age and its one author, not what it did.** The trial's code was thrown away; what is needed to repeat it is below.

Machine: Apple M3 Ultra, Rust 1.95.0, containers for arm64 Linux. `samael` itself ran on the Mac and was not run on Linux here; its own CI does that.

## 1. Signing

Each document was built three ways: answer signed, assertion signed, both. RS256, SHA-256, exclusive canonicalization, a 2048-bit key.

**Values tried:** accents and Japanese; combining marks, zero-width and right-to-left characters; `R&D <b>"quoted"</b> &amp; &#13; ]]>`; LF, CRLF, CR, tab, U+0085, U+2028, U+2029, U+00A0; leading and trailing spaces; joined emoji; `admin@example.com<!-- -->.evil.example`, `<!--`, `<![CDATA[x]]>`, `<?pi x?>`; `&xxe; <!DOCTYPE a>`; 64 KB in one value; an empty value; 300 groups; `zoë&<!--x-->@example.com` as the NameID; all of them together. Then 3,000 documents whose attribute names, values and NameIDs were drawn at random from everything XML allows.

| Judge | Version | XML code | Result |
|---|---|---|---|
| `xmlsec1` | 1.3.9, Alpine 3.23 | libxml2 2.13.9 | 88 of 88 signatures, and 4,000 of 4,000 on the random ones |
| python3-saml, `strict`, schema check on | 1.16.0, Debian 13 | libxml2 2.9.14, xmlsec 1.2.41 | all 66 accepted. It trims values and drops an empty one, by its own code |
| mod_auth_mellon | 0.19.1, Debian 13 | lasso 2.8.2, xmlsec 1.2.41 | a whole sign-in, with its signed request and our answer signed twice; the first line of each value was read back by eye |
| node-saml | 5.2.0 | xmldom 0.8.15, xml-crypto 6.4.0, **no libxml2** | 54 of 66 accepted. It refused the 12 with U+0085 or U+2028 |

- **The refusals are node-saml's fault, and ours to avoid.** xmldom turns U+0085 and U+2028 into line breaks, which is a rule of XML 1.1, before it checks the signature. U+2028 comes along when a name is pasted from some editors.
- node-saml also reads CR and CRLF back as LF.
- **Controls:** altered copies and another certificate were refused by `xmlsec1`, python3-saml and node-saml every time. An altered answer did not open the page behind mod_auth_mellon.
- `samael` refuses to build a document holding U+0000, U+001F or U+FFFF, with an error.
- Three of the four judges share libxml2. A judge that does not is worth having for that alone.

**Time** (median and 99th percentile of 500):

| | One signature | Both |
|---|---|---|
| Email and 10 groups | 1.6 ms, 1.9 ms | 3.1 ms, 3.5 ms |
| All the odd values, 64 KB and 300 groups among them | 2.6 ms, 3.0 ms | 4.9 ms, 5.6 ms |

**What the ready-made call does not do**, and editing its template before signing does (checked with `xmlsec1`, python3-saml and node-saml):

- `NotBefore` earlier than now. It is exactly the time of signing, so an app whose clock runs behind may refuse it.
- `NameQualifier` and `SPNameQualifier`, which Slack documents.

A template for two signatures needs `sign_xml` twice. After one, the text still holds an empty signature. A third call is an error.

**Keys.** `PrivateKey::from_rsa_pkcs1_der` takes the form our key ring already stores for RS256. Printing a key for debugging shows `<redacted>`. The certificate `samael` makes is accepted by OpenSSL 4.1.1 and by the judges.

## 2. `xmlsec1` in a process of its own

- **Size:** 11.9 MB for Alpine with it, 8.7 MB without: `xmlsec`, libxml2, libxslt, libltdl and xz. An image without OpenSSL's libcrypto would need that too.
- **Time:** median 11.0 ms and 99th percentile 14.9 ms for each signature, 780 a second with eight at once. Starting an empty process took 0.3 ms.
- **The key** goes in on a pipe (`--privkey-pem /dev/fd/3`) and the document on standard input (`/dev/stdin`; a plain `-` is taken for a file name). Neither touches a disk or the command line.
- **How it fails:** exit code 1 and lines on standard error for broken XML, a missing template and an empty or broken key. With a bad key it also prints 972 bytes of help on standard output, so output is read only after the exit code.
- It signs a document with a DOCTYPE, an external entity included, and exits 0.
- It only signs. We would build and escape the document and read requests ourselves.

## 3. Reading a request

`UnverifiedAuthnRequest::from_redirect_url_with_max_bytes(url, 65536)`, then `validate_unsigned` or `verify_and_validate`.

| Sent | What happened |
|---|---|
| 1 GiB of spaces in a 1.4 MB address | Refused on length, 0.02 ms, nothing allocated |
| The same, with `samael`'s own limit of 4 MiB | Refused after 4 MiB, 4 ms, 9 MiB of memory at most |
| 32 MiB in a 44 KB address | Refused after 64 KiB, 0.1 ms, 138 KiB |
| 200 to 200,000 nested elements | Refused, deeper than 128 |
| 50,000 attributes; 1,500 namespaces | Refused, over 2,048 and 256 |
| DOCTYPE in either case, entities in entities, external entity, undeclared entity | Refused |
| Comment or CDATA inside the Issuer | Read as the whole text, so `ours<!-- -->.evil.example` does not match ours |
| Two Issuers, an element inside the Issuer, two roots, wrong root, wrong namespace, the same attribute twice | Refused |
| Reply address not registered, or an unknown index | Refused |
| Expired, or for another login server | Refused. It allows 90 seconds of age and 180 of clock difference |
| UTF-16, broken UTF-8, NUL, cut or trailing bytes, not compressed, not base64, empty | Refused |
| An ID with a quote or a tag in it | Refused |
| **An ID of 60,000 letters** | **Accepted**, and it would come back in our answer |
| **`RelayState` of 3.9 MB, with `samael`'s own limit** | **Accepted.** Refused with ours |

**A signature over the address**, with a request signed by mod_auth_mellon: accepted as sent. Refused with `RelayState` changed, the signature changed, removed or left out with its algorithm, SHA-1 named as the algorithm, `SAMLRequest` given twice, and the parameter's name percent-encoded.

A signed request cannot be read as unsigned (`SignatureVerificationRequired`). Many apps sign theirs whether or not anyone checks. To accept one without a certificate, our module has to leave `SigAlg` and `Signature` out before parsing, which works. The answer goes only to the registered address either way.

**By POST:** an unsigned request is read with the same rules (three tried). This matters because Slack's page says it supports POST and not redirect, without saying which direction it means.

**Panics:** none in 38 million altered requests over nine minutes on 28 cores: text before compression, compressed bytes and the address. 505,000 of them were accepted. The code that is not tests has about 50 places that assert or expect, some of them checked at compile time; the ones on this path guard conditions the code has just established. Its crates forbid `unsafe`. So a panic is possible in principle, was not found, and must end one request only.

## 4. The project

- **Who:** one author, with 109 commits; the next has 8. 110 stars, 1.2 million downloads, nearly all of the 0.0 versions. No open issues.
- **How old:** the C libraries left on December 17 in one commit of 42,000 added lines. 0.1.0 followed four days later. GitHub shows no review by anyone else.
- **Vulnerabilities:** two reported on November 29 ([memory exhaustion](https://github.com/njaremko/samael/issues/105), [audience not checked fully](https://github.com/njaremko/samael/issues/106)), closed on December 17. Both are in receiving answers, which we do not do. **Neither has an advisory** in RustSec, OSV or on GitHub, and there is no security policy. 0.0.22, which has them, is not withdrawn.
- **Its tests:** about 590 test functions and five fuzz targets. We ran two groups:
  - six tests against `xmlsec1` 1.3.9, in both directions and byte for byte on the canonical form: all pass;
  - the sweep over `xmlsec`'s own vectors, `merlin-exc-c14n-one`, `phaos-xmldsig-three` and `xmldsig11-interop-2012` among them: passes. **It says less than it sounds.** Of more than 650 files, five are expected to verify against a known certificate, because `samael` supports only the shapes SAML uses. The rest show that it refuses and does not crash.
- **What it brings in:** 13 crates we do not have (five of its own, `quick-xml`, `flate2` and four under it, `jiff` and one under it). `cargo deny` passes with our `deny.toml`. `rsa` 0.10.0 is there already, through `webauthn-rs`; RustSec lists its timing leak (RUSTSEC-2023-0071) as fixed in that version.

**What the other Rust servers use:** FerrisKey writes its own over `aws-lc-rs` and `quick-xml`. rIDM writes its own over `roxmltree`. Rauthy and Kanidm have no SAML; a Kanidm maintainer argues against adding it. None uses `samael`.

## 5. What three apps ask for

Read on 2026-12-24 in their own pages. **None was signed in to.**

| | GitHub Enterprise Cloud | Slack | Google Workspace (as the app) |
|---|---|---|---|
| Signature | [One of the two](https://docs.github.com/en/enterprise-cloud@latest/admin/managing-iam/iam-configuration-reference/saml-configuration-reference): "by signing the `<Assertion>` element or by signing the `<Response>` element". Its metadata asks for neither in particular | [The answer](https://slack.com/help/articles/205168057-Custom-SAML-single-sign-on). [Cloudflare's guide for Slack](https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/saas-apps/slack-saas/) signs both | [The key is the one "used to sign the SAML response"](https://support.google.com/a/answer/12032922?hl=en). Which element is not said |
| NameID | Any persistent format, readable, never transient | `persistent`, with `NameQualifier` (the workspace) and `SPNameQualifier` (`https://slack.com`); never changes for a person | [`emailAddress`](https://support.google.com/a/answer/6330801?hl=en): the main address, capitals matter |
| Required attributes | None | `User.Email` | None |
| Optional attributes | `full_name`, `emails`, `public_keys`, `gpg_keys` | `User.Username`, `first_name`, `last_name` | Any, kept for the session |
| Also | `Audience`, `Recipient`, and `Destination` when the answer is signed; `SessionNotOnOrAfter` ends its session (otherwise 24 hours) | No single logout; ignores our session length | `Audience`, `Recipient`; **at most 2 kB of attributes, or the sign-in fails; the legacy profile takes only ASCII** |

GitHub's page also says "If your IdP signs the assertion, GitHub will ignore the assertion". That contradicts the line about signing either, and probably means the `Destination`. Try it before the GitHub template says "both".

For the Google template: send no attributes unless asked, since groups alone can pass 2 kB.

## 6. Looked at again before ticket 32

On 2026-12-27, as ADR 0009 asks. **Nothing changes the choice: `=0.1.0` stands.**

- **Releases:** 0.1.0, of December 21, is still the newest on crates.io and is not withdrawn. Its crate begins with the checksum `d7baff14`. GitHub shows no releases and no tags.
- **Code:** the last commit is `6dc6505f2`, of December 21, which is the one tried here. Six days without a commit say nothing either way.
- **Issues and pull requests:** none open. None was opened, closed or changed after December 17.
- **Vulnerabilities:** none listed for `samael` in RustSec, in OSV or on GitHub, so the two of November 29 still have none. Of what it brings in, `quick-xml` is at 0.43, and RUSTSEC-2026-0194 and 0195 are fixed in 0.41.
- **Wiping a key is not complete**, and its README says so: `rsa` 0.10.0 leaves one of the numbers worked out from the key, and what it needs while it signs, in memory that is not wiped. What we hold ourselves we can wipe.

## To repeat it

**Dependency:** `samael = { version = "=0.1.0", default-features = false, features = ["idp"] }`

**Signing:**

```rust
let signer = IdentityProvider::new(SigningCredentials::new(PrivateKey::from_pem(&key)?, Certificate::from_pem(&cert)?)?);
let answer = AuthnResponseParams::new(issuer, app_entity_id, reply_url, name_id)
    .name_id_format("urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress")
    .attributes(&attributes) // ResponseAttribute::many(name, &values)
    .signing(ResponseSigning::ResponseAndAssertion);
let xml = signer.sign_authn_response(&answer)?;
```

To change what the call does not offer: `build_response_template`, edit, `to_xml_document`, then `samael::crypto::sign_xml` once for each signature.

**The judges' images:**

```dockerfile
FROM alpine:3.23@sha256:469c9ea410b9215eaee7976ba6c0639039b444be8e5d638f7abbada189971eb2
RUN apk add --no-cache xmlsec=1.3.9-r0

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update && apt-get install -y --no-install-recommends python3-onelogin-saml2 apache2 libapache2-mod-auth-mellon

FROM node:24-alpine@sha256:deb5d6677935319519001805859a80efb24b45a7e9e291f574809f3b938eba6f
RUN npm install --ignore-scripts @node-saml/node-saml@5.2.0
```

**`xmlsec1`,** once for each signature, in a container with `--network none`. `--lax-key-search` is needed because the answer carries its certificate: without it 1.3 looks for that one and says `KEY-NOT-FOUND`. With another certificate it still fails, as it should.

```sh
xmlsec1 verify --lax-key-search --enabled-key-data rsa --pubkey-cert-pem cert.pem \
  --enabled-reference-uris same-doc \
  --id-attr:ID urn:oasis:names:tc:SAML:2.0:protocol:Response \
  --id-attr:ID urn:oasis:names:tc:SAML:2.0:assertion:Assertion \
  --node-xpath "/*[local-name()='Response']/*[local-name()='Signature']" answer.xml
```

The assertion's is `/*[local-name()='Response']/*[local-name()='Assertion']/*[local-name()='Signature']`.

**python3-saml:** `strict` on; `wantMessagesSigned` and `wantAssertionsSigned` as signed; `wantNameId`, `wantXMLValidation` and `rejectDeprecatedAlgorithm` on; `wantAttributeStatement` off for answers without attributes.

**node-saml:** `validatePostResponseAsync` with `wantAuthnResponseSigned` and `wantAssertionsSigned` as signed, `audience`, `idpIssuer`, `acceptedClockSkewMs: 0`. Answers last five minutes, so make them just before.

**mod_auth_mellon:** `MellonEnable auth` on a page that prints its environment, `MellonSignatureMethod rsa-sha256`, `MellonSecureCookie Off` for plain HTTP, and metadata of ours with `WantAuthnRequestsSigned="true"`. Follow the redirects with a cookie jar, answer the request, and post `SAMLResponse` and `RelayState` to `/mellon/postResponse`.

**`xmlsec1` signing:**

```sh
xmlsec1 sign --lax-key-search --privkey-pem /dev/fd/3 --id-attr:ID urn:oasis:names:tc:SAML:2.0:protocol:Response /dev/stdin 3<key.pem <template.xml
```

**`samael`'s own tests,** from its commit `6dc6505` with `xmlsec1` on the path and `SAMAEL_XMLSEC_TESTS` naming a checkout of `lsh123/xmlsec` at `899c4b0`:

```sh
cargo test --locked -p samael --all-features --test xmlsec_interop -- --ignored
cargo test --locked -p samael --all-features --test conformance_suites -- --ignored xmlsec_xmldsig xmllint_differential
```

## Not checked

- Any real app: GitHub, Slack and Google were read, not signed in to.
- SimpleSAMLphp.
- Whether `rsa` 0.10.0 takes the same time whatever the key. RustSec's word is taken for it.
- Memory use inside a running Hallkeep.
- Answers with encrypted assertions, and single logout. Neither is planned.
