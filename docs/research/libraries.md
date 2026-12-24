# Building blocks: which libraries

> Research from 2026-12-23, kept as it was reported. It is evidence, not a decision: the decisions are in [docs/adr](../adr/README.md). Versions and prices were true on that date.

**Hallkeep building blocks: use samael 0.1 for SAML signing (it is now pure Rust), and write the OIDC provider ourselves over jsonwebtoken.**

I read everything on 2026-12-23 from source, crates.io, RustSec and GitHub advisories, and built or ran nothing.

**What changed:** the known objection to samael is out of date. Version 0.1.0 (2026-12-21) removed libxml2, xmlsec1 and OpenSSL.

## Picks

| Need | Pick | Licence | State |
|---|---|---|---|
| OIDC provider | Our own code | n/a | No crate fits |
| JWT | jsonwebtoken 12.0.0, `aws_lc_rs` feature | MIT | One 2026 advisory, fixed in 10.3.0 |
| Crypto | aws-lc-rs 1.20.0 | ISC, Apache-2.0 | Active; needs a C compiler to build |
| Passkeys | webauthn-rs 0.6.3 | **MPL-2.0** | No OpenSSL since 0.6; README reports a SUSE audit |
| Passwords | argon2 0.6.0 | MIT/Apache | No advisories found |
| TOTP | totp-rs 6.0.0 | MIT | One advisory, fixed in 2022 |
| SAML | samael 0.1.0, exact pin | MIT | See below |
| Web | axum 0.8.9 | MIT | Next release has breaking changes queued |
| Postgres, migrations | sqlx 0.9.1 | MIT/Apache | CI file lists Postgres 13 and 17, not 18 or 19 |
| OpenAPI | utoipa 6.0.0, utoipa-axum 0.3.0 | MIT/Apache | All five servers use utoipa |
| Email | lettre, 0.11.26 or later | MIT | 12 RustSec advisories in 2026, all fixed by 0.11.26 |

**Licence decision needed:** `deny.toml` does not allow MPL-2.0, which covers webauthn-rs and its crypto-glue dependency. MPL is file-level copyleft, so I read it as compatible with Apache-2.0 distribution (not legal advice). The alternatives are weak: 1Password's passkey crate is the client side, and webauthn_rp last released in April 2025.

## OIDC provider
All five servers write the protocol themselves. Rauthy also builds its own JWTs, Kanidm uses its own compact_jwt, and FerrisKey, rIDM and Issuerd use jsonwebtoken.

- **`oauth-as` 1.2.0** is the closest crate. Version 1.0.0 is self-certified for FAPI 2.0, but its README says "this crate is not an OP". It has one main author and dates from August 2026.
- **`authkestra-op`** claims to be a provider: 52 versions since July, still 0.x. I did not read its source.
- **`openidconnect` 4.1.0** has discovery, JWKS and ID token types, and suits a test client.

## SAML

| Option | Signs assertions | Checks signed requests | c14n evidence | C code | Main risk |
|---|---|---|---|---|---|
| samael 0.1.0 | Yes | Yes | CI compares bytes with xmlsec1 and runs xmlsec's suite | None | Engine is days old, one main author |
| danielkov/saml | Yes | Yes | Fuzzing, vendor fixtures | None | Alpha, one main author |
| saml-rs 0.11 | Yes | Yes | Via bergshamra, which runs the xmlsec suite | None by default | MPL-2.0, one main author, since May 2026 |
| xml-sec 0.10 | XML signatures only | Primitives only | Merlin, Phaos, W3C | None by default | Very large scope, one main author |
| ferriskey-saml | Yes | **No** | Inline tests, xmlsec1 check in CI | aws-lc only | Not on crates.io |
| xmlsec1 process | Yes | Yes | Reference implementation | libxml2 | Heavier image, process handling |

**Recommendation: samael**, with `default-features = false, features = ["idp"]`, behind one small Hallkeep module.
- It has the longest history here (2020) and a compatible licence.
- Its CI, including the xmlsec1 comparison, passed on the latest commit.
- Our CI should also verify every signed response with xmlsec1.
- **It does not yet meet ADR 0004's "established".** The pure Rust engine was committed on 17 December. OIDC ships first, so recheck it before SAML work starts.

**Fallback: xmlsec1 in its own process.** ADR 0004 already names it, and our CI would already have it. libxml2's maintainer stepped down in September 2025. Version 2.15.4 came out in September 2026, but I could not find who maintains it now.

Vendoring ferriskey-saml is legally fine (Apache-2.0, keep notices). But we would then own XML signature code, which ADR 0004 rules out.

**What version one can skip**
- **Verifying XML signatures:** offer only the redirect binding for requests. Its signature covers the URL string, not XML.
- **Parsing app metadata:** the admin enters the entity ID and reply URL.
- **Extras:** single logout, encryption, artifact and ECP.

It must still parse the request for ID, issuer and reply URL. Treat these as untrusted, cap the decompressed size, refuse DOCTYPE, and send only to a registered reply URL.

Accepting a customer's own SAML login (ADR 0001) does mean verifying outside XML. Give that its own ADR.

## Keeping organizations apart
Use both:
1. **Typed wrapper:** queries run only through a transaction opened for an organization, which calls `set_config(..., true)` so the value ends with the transaction.
2. **Row level security** as the backstop, with `FORCE`.

Things to handle:
- Superusers and `BYPASSRLS` roles skip policies silently, so check the role at startup.
- Unique and foreign key checks bypass policies. Put the organization in those keys and never echo such errors.
- People span organizations, so sign-in lookup needs its own narrow path.
- sqlx 0.9 rejects dynamic SQL strings unless wrapped in `AssertSqlSafe`, which is easy to search for in review.

## Other risks
- webauthn-rs needs `danger-allow-state-serialisation` to keep sign-in state in Postgres. Store it server side, single use, short expiry.
- samael and webauthn-rs bring RustCrypto in beside aws-lc-rs. RustSec lists the `rsa` timing flaw as fixed in 0.10.0, the version samael uses.

## Unverified
- samael against real apps.
- How many apps require signed or POST requests.
- sqlx on Postgres 18 or 19.
- Memory use of any pick.

**Confidence:** high on versions, licences and advisories; medium on samael.

## Sources
- [samael](https://github.com/njaremko/samael) (README, CHANGELOG, `flake.nix`, `tests/xmlsec_interop.rs`)
- [ferriskey-saml](https://github.com/ferriskey/ferriskey/tree/main/libs/ferriskey-saml) and [issue 1260](https://github.com/ferriskey/ferriskey/issues/1260)
- [danielkov/saml](https://github.com/danielkov/saml), [saml-rs](https://github.com/salasebas/saml-rs), [bergshamra](https://github.com/kushaldas/bergshamra), [xml-sec](https://github.com/structured-world/xml-sec), [xmlsec](https://github.com/lsh123/xmlsec)
- [oauth-as](https://github.com/MattJackson/oauth-as), [authkestra-op](https://crates.io/crates/authkestra-op), [openidconnect docs](https://docs.rs/openidconnect/4.1.0/openidconnect/)
- [webauthn-rs](https://github.com/kanidm/webauthn-rs), [jsonwebtoken changelog](https://github.com/Keats/jsonwebtoken/blob/master/CHANGELOG.md), [sqlx](https://github.com/transact-rs/sqlx) (changelog, CI)
- [RustSec advisory-db](https://github.com/rustsec/advisory-db)
- [Postgres row security](https://www.postgresql.org/docs/18/ddl-rowsecurity.html), [Postgres `set_config`](https://www.postgresql.org/docs/18/functions-admin.html)
- [SAML bindings, section 3.4.4.1](https://docs.oasis-open.org/security/saml/v2.0/saml-bindings-2.0-os.pdf), [libxml2 status](https://en.wikipedia.org/wiki/Libxml2)
