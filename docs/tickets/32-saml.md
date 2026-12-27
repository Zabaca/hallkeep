# 32. Signing in to apps by SAML

**Outcome:** the apps that companies pay for and that take only SAML let people in through Hallkeep.

**Read:** ADRs 0004, 0009 (its list of duties is part of this ticket); `docs/research/saml-library.md`.

**Owns:** `crates/saml`, its modules in `store`, `api` and `console`; new rows in `docs/refusals.md`.

## 32a, ahead of 31

The crate alone, since it needs nothing of the others: reading a request, making and signing an answer, our metadata, reading the app's metadata, every duty of ADR 0009, with its fuzzing and `xmlsec1` in CI. No database, no pages, no route: what the rest has to give it is an argument. 31 then finds a crate that works, and this ticket goes on with storing, pages and whole sign-ins.

## Build

- **Signing in** started by the app (redirect and POST) and started from my apps, through `decide_access` like every other way. The answer goes only to a registered address, never to the one in the request unless it is that one.
- **Our metadata** and certificate for each organization, at an address and as a file. Changing the certificate: the next is shown first, both can be told to the app, and nobody is warned after the fact: Home says so 60 days before one ends.
- **What the app gets:** name id (address, a permanent id, or one kept from elsewhere), attributes by the names the app wants, groups. The usual settings suit GitHub, Slack and Google as their pages say; the rest is under Advanced.
- **Everything ADR 0009 lists:** 64 KiB, length of the ID, odd characters, `NotBefore`, Slack's qualifiers, no empty signature, a signed request without a certificate, errors of our own.
- **The app's metadata** is read for four things only (its id, its addresses, its certificate, whether it signs), pasted or fetched by the client of 31, shown before it is saved. DOCTYPE refused, size limited.
- Not in this version: single logout, encrypted answers.
- **Refused, each with a test:** an unregistered address, another organization's app, an old or repeated request, a request altered after signing, a name that breaks out of its element, somebody without access.
- Explaining and trying a sign-in (18) work for SAML too.

## Done when

The checks ADR 0009 asks for run in CI, and each is seen to fail on an altered answer. Whole sign-ins with SimpleSAMLphp, mod_auth_mellon and a self-hosted GitLab pass in the weekly run and once now. Property tests over names in many scripts read back what went in.

## Result of 32a

Built 2026-12-27: `crates/saml`, with nothing that calls it yet. `samael` was looked at again first and `=0.1.0` stands ([research](../research/saml-library.md), part 6).

**What the rest of 32 has to know**

| | |
|---|---|
| Reading | `Asked::read` says which app claims to have sent a request; `Asked::of` holds it against that `App`, the address it came to and the time. While the person signs in, keep the id, the address, `RelayState`, `again` and `quietly`, and take the address through `App::address` afterwards, so that the app counts as it is by then |
| **Sent again** | The crate has no memory. Each id is to be taken once for an app, and kept for twice `REQUEST_COUNTS_FOR` (ten minutes) |
| Answering | `Answer::sign` and `NoAnswer::sign` take a `Registered`, so the address and the app always belong together. A `Signer` holds the login's id, its key and its certificate, so the sender and the key belong together too: open one only from rows of one organization, read in its own scope. The ids are 160 random bits each. A `Posted` goes into no log |
| Keys | `NewKey::make` gives the private key as PKCS #8 bytes for the key ring, and the certificate to store as it is |

**Decided here**

- **A signed request without a certificate** is read as if it had no signature, and `Request::proven` is false. There is no "check it if there is one": whoever alters a request can take the signature away too.
- **An app that signs has to send its requests by redirect.** One by POST has its signature inside the document, and ADR 0009 does not check those. Such an app works with its check turned off, and the page has to say so.
- **What a person is called is told as it is or not at all.** ADR 0009 takes odd characters out of values. In a name that decides who somebody is, that could make one person's name into another's, so such a name refuses the answer (`UnfitName`). Attributes are cleaned, and a line break of any kind in one becomes a space.
- **Every document is read again before it goes out**, and has to say what was meant, with each signature filled.
- **A request that names a person** (`Subject`) is refused, since the app would take whoever signs in for that one.
- **What an app asks about the way of signing in and the kind of name** is not looked at. The answer says `unspecified`, which claims nothing, and the kind of name is the app's setting.
- **An RSA key of 2,048 bits, and a certificate for five years.** Longer is common, but about 2030 is how long such a key is thought good for.
- An address may begin with `http://`. Whether it may be saved is for `config`, as with OIDC.

**Measured** on an arm64 Mac, release build: an answer signed twice and read again 3.2 ms, a request read 0.01 ms. 1.8 million altered requests and files of metadata, once: no panic. `scripts/test-saml` takes about a minute, most of it making the three images.

**Not checked**

- A real app, SimpleSAMLphp, mod_auth_mellon and GitLab: they need the pages.
- The fuzz targets `saml_request` and `saml_metadata` compile; the fuzzer itself was not run here.
- An app that signs its redirects with an elliptic curve in the form that OpenSAML writes is refused: `samael` reads only the other form.
- The private key is wiped where we hold it. The library leaves parts of it in memory (research, part 6).
