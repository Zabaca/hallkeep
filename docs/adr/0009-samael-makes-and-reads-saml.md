# 9. `samael` makes our SAML answers and reads the requests

Status: accepted, 2026-12-24

## Context

ADR 0004 left the SAML library to be settled by trying it, with `xmlsec1` in a process of its own as the fallback. For company login Hallkeep makes signatures over documents it builds itself. It checks no signed XML from outside in the first version.

`samael` 0.1.0 came out on 2026-12-21. One person rewrote its engine in Rust between December 17 and 21, and GitHub shows no review by anyone else. By ADR 0004's own word it is not "established". The question was whether it is right, and what happens if it is not.

What was measured on 2026-12-24 (commands and details in [the research](../research/saml-library.md)):

| | `samael` 0.1.0 | `xmlsec1` 1.3.9 in a process |
|---|---|---|
| Signatures that `xmlsec1` accepts | 4,088 of 4,088, over names and values with accents, markup, line breaks, emoji and comment-like text | is the reference |
| Strict receivers | python3-saml, mod_auth_mellon (a whole sign-in) and node-saml accept them, except as below | not tried |
| Time to sign, 2048-bit RSA | 1.6 ms, or 3.1 ms for answer and assertion both, on the Mac itself | 11 ms each, in a container on the same Mac |
| What it adds | 13 crates, no C | about 3 MB on Alpine: `xmlsec1`, libxml2, libxslt and two more |
| Reading requests | 52 hostile and odd ones: it let one through that we would refuse, an ID of 60,000 letters. No panic in 38 million altered ones | does not read requests |
| How the key reaches it | in memory | on a pipe, so neither a disk nor a command line sees it |

A wrong signature here does not let anyone in: the app refuses it, and someone notices. The mistakes that could let the wrong person in are a value that breaks out of its element, a request answered to the wrong address, and a private key that leaks. The first two were tried and refused. For the third, the `rsa` crate's known timing leak is fixed in the version used, 0.10.0, which `webauthn-rs` already brings in.

## Decision

- **`samael`, pinned to exactly `=0.1.0`, with `default-features = false, features = ["idp"]`.** It builds and signs our answers and reads requests. Only one small module of ours touches it.
- **RS256 with exclusive canonicalization, signing both the answer and the assertion inside it,** unless an app's settings say otherwise. That covers what GitHub, Slack and Google document, and every strict receiver tried accepts both. None of the three was signed in to yet.
- **It is not used to check signed XML from outside.** A customer's own SAML login (ticket 45) needs that and gets its own ADR.
- **We do not write or patch XML signing ourselves.** If `samael` fails us, the fallback is `xmlsec1`, which works and is measured.

## Consequences

**The module that uses it has to:**

- give its own limit of 64 KiB for a request. `samael`'s own is 4 MiB, and it then accepts a `RelayState` of 3.9 MB. It has no limit of its own on the length of a request's ID, so we set one;
- take U+0085, U+2028 and control characters out of values before signing. node-saml refuses a signature over the first two, because its XML reader changes them to line breaks. `samael` refuses to build with control characters, so a stray one in a name would otherwise stop that person's sign-in. What decides who somebody is at the app (the name id and its qualifiers) is refused and not cleaned, since a cleaned one can be somebody else's;
- set `NotBefore` a little before now, and Slack's name qualifiers, on `samael`'s template before it is signed. The ready-made call offers neither. A template for two signatures is signed twice, and one signed once still looks whole, so the module refuses to return a document with an empty signature in it;
- decide what a signed request means when the admin gave no certificate. `samael` refuses to read one as unsigned;
- write its own errors, because `samael`'s repeat parts of what was sent.

**CI checks for good, on every change:**

1. Every kind of answer we send, with the odd values and a few hundred random ones, verifies with `xmlsec1` from an image pinned by digest. An altered copy and another certificate must fail in the same run, so that a check that accepts everything is noticed.
2. python3-saml in strict mode and node-saml accept them and read back the values that went in. node-saml matters because the others all use libxml2 and would share its mistakes.
3. The hostile requests in the research are refused, and altered ones never panic (R20).
4. `cargo deny`. It is not enough here: two vulnerabilities reported to `samael` on November 29 were closed on December 17 with no published advisory, so `cargo deny` knows of neither. Someone reads its closed issues and its changelog before every update, and at each release of ours.

A whole sign-in with mod_auth_mellon belongs in the weekly run.

**What would change this choice:**

- `xmlsec1` or a strict receiver refuses something `samael` signed and the fault is `samael`'s;
- a vulnerability in making or reading that stays open for a month, or a year without a release;
- a need to keep the key in hardware, or to sign with `aws-lc-rs`: `samael` signs only with a key it holds;
- a second Rust library with several maintainers and an outside audit.

## Alternatives considered

- **`xmlsec1` in a process of its own.** Over twenty years of use, and the check the others are measured against. But it only signs: building the document, escaping values and reading requests would be our own code, which is where the mistakes that let someone in would be. It also puts libxml2 into the image, whose own README advises against using it on untrusted data. It stays as the judge in CI, where its age is worth most and its cost nothing.
- **Our own signing over `aws-lc-rs`, as FerrisKey and rIDM do.** ADR 0004 rules it out.
- **`samael` 0.0.22**, the version people have used for years. It needs the C libraries and has the two vulnerabilities above.
- **Waiting.** SAML is several tickets away, and nothing is lost by looking at `samael`'s releases and issues again when ticket 32 starts.
