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

## Result

Built 2026-12-24. An app that is given the issuer, its client id and its secret signs people in. Migration `0005`.

**For the tickets that build on it**

| Ticket | What it needs to know |
|---|---|
| 07 | Discovery is at `/.well-known/openid-configuration`; the rest is where `core::OidcAddresses` says. Until the first signing key is made, a moment after setup, keys, token and userinfo answer 503 |
| 11 | `CodeTaken` and `end_app_session` are in `core::Connections`. An app session's `sid` is in both tokens. At token and userinfo, `decide_again` is the last thing read before the answer: keep that for refresh |
| 11 | `KeySet::check_hint` takes an ID token that has expired and is otherwise right |
| 14, 18 | The event `app_request_refused` holds which fault it was, what was sent and what is allowed, cut and cleaned, never a code, secret or token. The entry is found by the reference on the page, or in the answer to the app |
| All with a parser | A fuzz target goes into `fuzz/`, and what it calls into the crate, with a property test over the same function |

**Checked**

| | |
|---|---|
| Mutants | 317 on this ticket's lines. The first run in CI was green and had judged few of them: the time limit was shorter than the tests, and running into it counts as noticed. With a longer one (`.cargo/mutants.toml`), nine survived. Eight have a test now, and the ninth was a branch that could never run. Ticket 04's run had 15 in `signin` that were not judged either, and they are still to be run |
| Tests | 22 of the running program as an app sees it, 26 in `oidc`, 6 in the store for codes. The ID token is checked with `jsonwebtoken` against the published keys |
| In a browser | A small app in `tests/browser/app.ts`, added with the command, signs someone in, in two tabs opened at once too. It checks the ID token by itself. The four new pages at 360 and 1440 px, light and dark, without a finding of axe |
| Fuzzing | Two minutes each without a crash: 6.9 million authorization requests, 18.6 million token requests. Run with coverage and without the address sanitizer, which needs a nightly compiler |
| Guards taken out by hand | Reading the profile after the decision gave an app tokens after access was lost. One cookie for all tabs lost the first tab's request. A test failed for each |
| Not checked | The OpenID suite and a real product: ticket 07. Safari and Firefox |

**Decided here**

- *A code is used up first, then held against the request.* A wrong redirect address or verifier ends the sign-in it was for. A code of another app is left as it is, and answered like one that is unknown.
- *A pending request goes in the same transaction that makes its code,* so it counts once. Coming back to it says "This sign-in is over".
- *Tabs opened at once:* a browser that shows no cookie gets one for each request, for an hour, and it goes when the code is made. A tab that waits at the sign-in page still asks for the passkey after another tab has signed in, as ticket 04 has it.
- *A request sent as a form is always kept, and answered with a redirect to our own address,* since browsers leave our cookies out of another site's form.
- *Through which organization* is chosen by a link, because the pages may not send a form that ends at an app.
- *`prompt`:* `select_account` is a new sign-in, and `consent` is passed over. With `none` the app gets `login_required`, `interaction_required` or `access_denied`. A hint that does not check counts only with `none`. When someone else signs in than the app meant, it gets `login_required`.
- *What scopes ask for is told at userinfo,* and in the ID token only through the claims parameter or, for groups and roles, the app's setting.
- *`acr`* is `phr` for a passkey, `mfa` or `sfa`.
- *The free port* is for apps without a secret, on `127.0.0.1` and `[::1]`, not `localhost`.
- *Userinfo that is refused is in the program's log and not in the audit log,* because an app asks as often as it likes.

**Changed outside this ticket's files**

- `core`: the trait `Connections`, the event `app_request_refused`, and the scopes in `app_opened`. `api` says both in its log.
- `keys`: a cookie for each request, the check for hints, and the two hashes of the standards.
- `signin`: finds that cookie, and has the page for choosing and three for refusals. `hallkeep` joins the two crates, and passes the signing keys on when they are read again.
- `.github/workflows/ci.yml` and `.cargo/mutants.toml`: 16 machines share the mutants, and each has time to be judged.

**Left**

- Anyone can fill an app owner's audit log with wrong requests. It needs a limit for visitors who have not signed in, which the API has only for keys and sessions.
- A page that sends a browser here over and over leaves a cookie each time, for an hour.
- Signing out at `sign_out_address`, refresh and revocation: ticket 11.
