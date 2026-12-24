# 06. OpenID Connect: the code flow

**Outcome:** a standard OIDC app signs people in through Hallkeep, and everyone without access is turned away with a page that says what to do.

**Read:** ADRs 0004, 0007; `docs/research/proving-it.md` sections 1 and 5; RFC 9700, RFC 6749, RFC 7636, RFC 9207, OpenID Connect Core and Discovery.

**Owns:** `crates/oidc`, its queries in `crates/store`; refusals R1 to R6, R14, R18, R21, R22.

## Build

- Discovery, keys, authorize (GET and POST), token, userinfo (GET and POST). Code flow only. Client authentication: basic, post, none for public apps. PKCE S256, required unless the app's setting turns it off, and always required for public apps.
- ID token and access token (JWT, `at+jwt`, five minutes, audience set) signed with the issuer's active key. `sub` from `subjects`, the same for this person and the organization that owns the app, forever. `iss` in every authorization response. `nonce`, `auth_time`, `acr`, `amr`, `at_hash`, `sid`.
- `email` and `email_verified` come from the person's own verified address, or are left out. The address on a membership is only what an organization wrote: sent to another organization's app it would let one admin pass for someone else's person.
- Scopes openid, profile, email, groups, roles; claims parameter as far as the Basic plan needs. An app may be set to receive groups and roles in the ID token, since many read them only there.
- `prompt` (none, login, consent, select_account), `max_age`, `login_hint`, `id_token_hint`, `acr_values`. Consent is not asked for a company's own apps.
- Redirect addresses match exactly. One exception, for native apps: the port of `http://127.0.0.1` and `http://[::1]`.
- A code lives 60 seconds and is used once. A second use ends the tokens from the first.
- `decide_access` runs at authorize, at token and at userinfo.
- **Refusals people see:** no redirect to an address that is not registered. The page says what happened in plain words, whether their account is fine, and gives a reference. The audit log holds what was sent and what is allowed. No access: "You are signed in as ..., but you do not have access to ...", with a way to switch person. The page never lists groups, rules or allowed addresses.
- The audit log says a sign-in was **issued** to an app, since we cannot see the app accept it.
- CORS on token, userinfo, keys and discovery only, for the app's registered origins.
- Tabs opened at once by a browser without our cookie each get another one, and the last wins, so the first tab's request is lost and it ends on the apps page. Restored tabs do this. Make each find its own request again, with a test of two.

## Done when

An integration test signs in as the app would, checking the ID token with `jsonwebtoken` against the published keys. (The `openidconnect` crate fails `cargo deny`: it brings `rsa` 0.9 with an open advisory. The outside judge is the OpenID suite, in ticket 07.) Every refusal row above has a test that swaps one thing at a time. Property tests cover redirect matching. Fuzz targets exist for the authorize and token parsers.
