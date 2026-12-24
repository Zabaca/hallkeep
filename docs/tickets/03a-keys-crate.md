# 03a. The keys crate

**Outcome:** secrets that open only where they belong, and tokens that are signed and checked in one place. A library with no database and no web in it.

**Read:** ADRs 0004, 0007; `docs/research/architecture-from-rivals.md` section 2; `docs/research/libraries.md`.

**Owns:** `crates/keys`; refusal R29. Built beside ticket 02, which owns `core` and `store`: take plain ids (`Uuid`) as arguments and add nothing to those crates.

## Build

- **Key ring:** read from a file or a variable, several keys with ids, newest encrypts, any opens. `hallkeep key-ring new` writes one. AES-256-GCM or XChaCha20-Poly1305 from the chosen library, with the purpose and the row's id bound in, so a value moved to another row does not open. Wrong or missing ring: refuse to start, and say what to do. The database remembers a check value, so a wrong ring is noticed at once.
- **Signing keys** for the issuer: states next, active, retired; published before use; retired ones published until what they signed has expired; RS256 by default and ES256; rotation as a function a timer calls. Private keys encrypted, zeroized, never in `Debug` output.
- **Tokens and codes** in general: random, 256 bits, stored as a hash, a readable prefix by kind (`hk_key_...`) so a leaked one can be recognised by scanners.
- **Signing and checking tokens:** one function signs claims with an issuer key and sets `kid`, `typ` and `alg`; one checks a token of ours with everything it must match given as arguments, so nothing can be left out by forgetting: algorithm (from our key, never from the token), `typ`, issuer, audience, expiry. Public keys as a JWK set.
- What the program must remember is given back as values to store (a sealed blob, a public key, a state, times), and rows come in the same way. Nothing here reads a clock or the environment by itself: time and randomness for ids come in, except the library's own random source for secrets.

## Done when

R29 has its tests: a sealed value moved to another row, purpose or organization does not open; one flipped bit does not open; the wrong ring does not open. A token is refused when its algorithm is changed (`none`, or the public key used as a shared secret), or its type, issuer, audience, time or key id is wrong, each tested alone. A secret printed with `{:?}` or put in an error shows nothing. Signatures are checked against vectors from outside (RFC 7515, RFC 8037 or Wycheproof), and so is the encryption. No mutant survives.
