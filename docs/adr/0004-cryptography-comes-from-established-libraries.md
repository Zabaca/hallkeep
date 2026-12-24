# 4. Signatures, hashing and token formats come from established libraries

Status: accepted, 2026-12-23

## Context

A setup mistake in a login server stops a sign-in, and someone notices. A mistake in checking or making a signature lets the wrong person in, and nobody does. SAML is the worst case: it signs XML, the same XML can be written several ways, and disagreements about which way was signed have repeatedly let attackers change who a message names.

## Decision

Hallkeep does not implement cryptography, password hashing, passkey verification, token signing or XML signatures. It uses established libraries for them, and its own code decides only what to sign and what to accept.

## Consequences

- **SAML waits on choosing a library, and that choice gets its own ADR before any SAML is written.** Rust had no obvious one on the date above: FerrisKey's authors rejected `samael` because it needs a chain of C libraries, and `saml` as alpha with one maintainer, and wrote their own. A C library kept in a process of its own is among the options.
- A library that turns out to be abandoned is a security problem, not upkeep. CI checks every dependency against the published vulnerabilities.
- Tests feed each library's edge what an attacker would send, because using a sound library wrongly fails in the same silent way.
- Using sound libraries is not an audit. The product is called alpha until someone outside has examined it.

## Amended 2026-12-23: what was chosen, and what waits

- **OpenID Connect is our own code over `jsonwebtoken` with `aws-lc-rs`.** No Rust crate is a complete provider, and the five Rust servers read all write the protocol themselves. The signing is the library's.
- **Passkeys are `webauthn-rs`**, under MPL-2.0. It is used unmodified, which that licence allows inside an Apache-2.0 program, so `deny.toml` allows it. A change to its files would have to be published.
- **SAML signing is meant to be `samael`.** Version 0.1.0 (2026-12-21) dropped the C libraries this ADR objected to, and its new engine was days old on this date. It is looked at again before SAML is built, and that ADR decides. The fallback is `xmlsec1` in a process of its own. Either way CI checks every signed response with `xmlsec1`.
