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

## Result

Built 2026-12-23. `crates/keys`, and `hallkeep key-ring new <file>`, which writes a file only its owner can read and never writes over one.

**Measured** on an arm64 Mac, release build:

| | RS256 | ES256 |
|---|---|---|
| Make a signing key | 28 ms | 0.2 ms |
| Open it | 0.13 ms | 0.01 ms |
| Sign a token | 0.67 ms | 0.03 ms |
| Check a token | 0.02 ms | 0.04 ms |

- Outside judges: 66 Wycheproof cases for AES-256-GCM and 272 for RS256 and ES256, and the two examples of RFC 7515, where our RS256 signature is the same as the RFC's byte for byte. They are in `crates/keys/vectors`. By hand, PyJWT read our JWK set, accepted a token of each algorithm and refused both when altered.
- `scripts/mutants`: 172 mutants, 14 minutes on a busy machine: 120 caught, 52 did not compile, none survived.

**Decided here**

- **The key ring is text,** one ring key on each line: `hk_ring_<id>_<secret>`. The last line is the newest. The id is made from the secret, so a typing mistake is noticed, and no two ring keys share an id by accident.
- **A sealed value** is a format byte, the ring key's id, the nonce, the ciphertext and the tag. Bound into it are its purpose, its row and its **owner**: the organization, or the person or issuer for rows that no organization owns. Purposes are a closed list; a new kind of encrypted column adds one.
- **The database remembers one check value for each ring key it was used with,** not one in all. With one, a ring that lost an older or a newer key would pass, and the loss would show only when a value failed to open.
- **A new signing key** is published 7 days ahead, signs for 90, and stays published 30 hours after: the longest token and the longest a copy uses the keys it read. No token is signed for longer than 24 hours, so nothing outlives its key. The very first key signs at once.
- **Only the active key can be opened to sign.** Its two halves are compared when it opens.
- **The library checks the signature, algorithm, issuer and audience; the times are checked here,** because `jsonwebtoken` reads the clock itself and accepts a token in the second it expires. No leeway on expiry, a minute for a token from a running copy whose clock is ahead.
- Claims that Hallkeep sets (`iss`, `aud`, `iat`, `exp`) or never uses (`nbf`) cannot be passed in to be signed.
- `aws-lc-rs` writes an RSA key as PKCS #8 and `jsonwebtoken` signs only with the PKCS #1 inside it, so the 26 bytes around it are cut off once, when the key is made. A wrong cut cannot pass: the public half is read from what is left.

**For ticket 03**

- The check values need a table of their own, with no organization. `KeyRing::verify` takes all of them and returns `RingCheck::Store` with one to add when the newest ring key has none. Reading and storing needs a lock that every starting copy takes: two copies first started with different key rings would each store a value, and then neither ring opens the database alone.
- `rotate` returns its changes in the order they must be made, in the transaction that read the keys and with other running copies locked out: two at once would each make a next key.
- A running copy reads the signing keys again every hour. Keys read six hours ago or more neither sign, check nor show themselves to apps, and the error says so.
- `KeySet::published` returns the rows it left out, and `KeyRing::load` may return a warning. Both are for the log.

**Left**

- Encrypting old values again with a newer ring key, so that an old one can be dropped. Until then ring keys are only added.
- An earlier value of the same row still opens if someone who can write to the database puts it back.
- A signing key that leaked cannot be replaced at once; `rotate` follows the calendar.

## Changed after review

Two reviewers, 2026-12-23. One finding blocked, the first.

- **A key ring put in `HALLKEEP_KEY_RING_FILE` was printed whole in the error.** Now the error says it belongs in `HALLKEEP_KEY_RING`. No error of the ring shows a path any more, because a damaged ring key would not be recognised as one.
- **A public key swapped in the database was trusted.** `KeySet::published` now takes the key ring, and leaves out a row whose private half does not open or does not match. The row is left out and not the whole set refused, so that one bad row does not stop every sign-in.
- **Keys kept in memory did not age.** They now carry when they were read. The JWK set is got with `KeySet::jwks(now)`, so a stale one cannot be shown either.
- `verify` returns a type that warns when it is dropped.
- `load` returns a warning when everyone on the machine can read the ring's file.
- The test for 256 random bits compares every four bytes. It passed before with half of them zero.
- `hallkeep key-ring new` writes a temporary file and gives it its name only when it is whole, says how to add a ring key when several copies run, tells a folder from an existing file, and does not panic when nobody reads its output. It uses `tempfile`, which the tests already brought in.

`id_token_hint` accepts a token that has expired, which `KeySet::check` never does. That is ticket 06's.
