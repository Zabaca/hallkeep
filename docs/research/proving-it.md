# How Hallkeep proves itself

> Research from 2026-12-23, kept as it was reported. It is evidence, not a decision: the decisions are in [docs/adr](../adr/README.md). Versions and prices were true on that date.

Hallkeep: how it proves itself without the agents' word (sources read 2026-12-23)

**Conclusions**
- Use outside judges: the OpenID suite, real proxies, other people's SAML and SCIM software. Pin their versions. Any edit to an "expected failures" file needs the independent reviewer.
- Conformance is not security. Issuerd, a certified Rust server, [says so](https://github.com/issuerd/issuerd/blob/main/docs/openid-conformance.md). The best attack list is competitors' 2026 advisories: Zitadel published [at least 60](https://github.com/zitadel/zitadel/security/advisories), many crossing organizations.
- NLnet, which funded Rauthy's audit, is effectively closed to us: its October 2026 policy bars AI-written code. Plan to pay for an audit.

**Order**
1. Before sign-in code: two-organization test fixture, refusal tests, mutation testing on each PR.
2. First OIDC: conformance suite, passkey browser tests.
3. Front check: tests behind real proxies.
4. SCIM, then SAML (after its library ADR).
5. Alpha: signed releases, private vulnerability reporting.
6. Before 1.0: audit, certification.

**1. OpenID suite**
- Runs self-hosted in Docker. authentik uses the [prebuilt images](https://github.com/goauthentik/authentik/blob/main/tests/openid_conformance/compose.yml) and runs Basic and Config in its main CI.
- Time on GitHub runners: [rIDM](https://github.com/ZerosAndOnesLLC/rIDM/tree/main/conformance), five plans, about 6 to 12 minutes. Issuerd, 43 plan runs, 21 minutes, nightly.
- First plans: Config and Basic, then RP-initiated and back-channel logout. Skip implicit, hybrid and dynamic.
- Two traps from rIDM: the suite's browser cannot run React pages (they drive it with Playwright), and Basic's clients send no PKCE, so "PKCE required" must be a per-app setting, default on.
- I found no suite files in the Rauthy, Pocket ID or Zitadel repos. Pocket ID v2.10.0 is [certified](https://openid.net/certification/certified-openid-connect-implementations/) for Config, Basic and Form Post.
- Certification: [$700 member, $3,500 non-member](https://openid.net/certification/fees/) per deployment. [Membership](https://openid.net/foundation/benefits-members/) is $50 individual, $1,000 for a company of up to 25. The [open source waiver](https://openid.net/certification/open-source-project-certification-policy/) needs membership and no primary maintainer paid for the work (whether $50 membership is enough: unverified). It requires [hosted-suite logs and a signed declaration](https://openid.net/certification/op_submission/).

**2. SAML**
- Messages we send: verify with xmlsec1, then sign in to SimpleSAMLphp, python3-saml and mod_auth_mellon (all updated in the last six weeks). authentik's CI uses [saml-test-sp](https://github.com/goauthentik/authentik/blob/main/tests/e2e/compose.yml).
- Messages we receive (a customer's outside login) are where wrapping attacks land. Cases: wrapped signature, comment inside NameID, missing audience or time check, replay, unbounded decompression. authentik had [all of these in 2026](https://github.com/goauthentik/authentik/security/advisories).
- Vectors: [xmlsec's tests](https://github.com/lsh123/xmlsec/tree/master/tests) (`merlin-exc-c14n-one`, `phaos-xmldsig-three`, `xmldsig11-interop-2012`); [samlsift](https://github.com/sriharifortitude/samlsift) generates wrapping cases (MIT, new, little known).
- [The Fragile Lock](https://portswigger.net/research/the-fragile-lock) broke ruby-saml and php-saml but not the XMLSec library: a point for the ADR. SAML Raider is a Burp extension, so manual use.

**3. SCIM (we send)**
- I found no conformance harness for senders. Use [scim2-server](https://github.com/python-scim/scim2-server) as the strict peer (not tried), plus our own fakes of real apps:
  - [Okta's behaviour](https://developer.okta.com/docs/api/openapi/okta-scim/guides/scim-20/), which apps are built for: look up by `userName`, then create; deactivate with `active: false`; never DELETE a user.
  - [Slack](https://docs.slack.dev/admins/scim-api/): no deletion; an email held by a deactivated user still blocks creation.
  - [GitHub](https://docs.github.com/en/enterprise-cloud@latest/rest/enterprise-admin/scim): `externalId` required, one filter per request, PUT erases what is omitted, DELETE irreversible.
  - [Entra](https://learn.microsoft.com/en-us/entra/identity/app-provisioning/application-provisioning-config-problem-scim-compatibility) by default sends `"False"` as text. Do not copy it.

**4. Passkeys**
- [Playwright 1.61+](https://playwright.dev/docs/release-notes) has a virtual authenticator.
- For refusals use [Chrome's protocol](https://github.com/ChromeDevTools/devtools-protocol/blob/master/pdl/domains/WebAuthn.pdl): bad signature, missing user verification, missing presence, counter and backup state.
- Test replay, wrong origin and another person's passkey against the API directly.

**5. Attack checklist** (each row is at least one refusal test)

| Must refuse | Source |
|---|---|
| Redirect address not an exact match; `user@host` tricks; `//evil.com` | RFC 9700 §4.1.3; Pocket ID GHSA-9h33-g3ww-mqff; Rauthy GHSA-3655-qc66-8pmp |
| Redirect to an unregistered address on error or `prompt=none` | §4.11.2; Pocket ID GHSA-2wvm-8mvp-22qv |
| Code used twice (also revoke its tokens), expired, or from another app | §4.2.4; Pocket ID GHSA-qh6q-598w-w6m2 |
| Code sent with a different redirect address | §4.5.2; Rauthy GHSA-55g7-fq48-7mr4 |
| `code_verifier` when no challenge was sent; PKCE `plain` | §4.8.2; ASVS 10.4.6 |
| Response without `iss` (mix-up) | §4.4.2.1 |
| Refresh token replayed, from another app, or after access ended | §4.14.2; Rauthy GHSA-7qh2-3hc5-2vqp; Pocket ID GHSA-w6p7-2fxx-4f44 |
| 307 after a password post; sign-in page in a frame | §4.12, §4.16 |
| Session id unchanged after sign-in; session alive after offboarding | ASVS 7.2.4, 7.4.2 |
| Pending second step moved to another person | Rauthy GHSA-8ch4-7jmc-49fj |
| Outside login finished in a different browser | Zitadel GHSA-fphg-99ff-7qrp |
| Linking by unverified email; key on issuer plus subject | ASVS 6.8.1; Zitadel GHSA-992q-9gwp-7r79 |
| Different answer or timing for unknown people | ASVS 6.3.8; Zitadel GHSA-9xr8-86q8-4f47 |
| Links built from Host or X-Forwarded-Host | Zitadel GHSA-8cr2-7rvm-hxq5 |
| Front check: client-sent `X-Original-URI`, malformed cookie, path normalization, client-sent identity headers | authentik GHSA-5wcc-hf24-rf5h, GHSA-fj56-5763-j8pp, GHSA-55mc-jpww-xm3p; RFC 9700 §4.13 |
| Front check cookie reused as a Hallkeep session | Rauthy GHSA-c5g2-hw29-h63g |
| Any id from another organization, on every route, including create with a chosen id | Zitadel GHSA-5gr8-8wfj-3rhc, GHSA-68mv-8rxc-2rrr |

Sources: [RFC 9700](https://www.rfc-editor.org/rfc/rfc9700.txt); ASVS 5.0 [V6](https://github.com/OWASP/ASVS/blob/master/5.0/en/0x15-V6-Authentication.md), [V7](https://github.com/OWASP/ASVS/blob/master/5.0/en/0x16-V7-Session-Management.md), [V10](https://github.com/OWASP/ASVS/blob/master/5.0/en/0x19-V10-OAuth-and-OIDC.md). A GHSA opens at github.com/OWNER/REPO/security/advisories/ID. I read most by title only. Run front check tests behind real nginx, Traefik, Caddy and Envoy, as authentik does.

**6. Tools** (placement is my judgment)
- Every PR: `cargo deny` (already there; it covers advisories, so skip cargo-audit), property tests for redirect matching and organization walls, [cargo-mutants on the diff](https://mutants.rs/pr-diff.html). Mutants matter most here: they expose agent-written tests that cannot fail.
- Weekly: all mutants, long fuzz runs of every parser, all conformance plans.
- Ban `unwrap` and panics in request code: Rauthy had remote process aborts (GHSA-wx92-7mmw-5x82).
- [cargo-vet](https://mozilla.github.io/cargo-vet/): wait for 1.0, and import others' audits; ours would be the agents' word again.

**7. Release**, against [OpenSSF Baseline v2026.08.28](https://baseline.openssf.org/versions/2026-08-28.html)
- Alpha: Level 1, plus private reporting and signed releases (both Level 2). [GitHub attestations](https://docs.github.com/en/actions/concepts/security/artifact-attestations) give SLSA Build Level 2. Pin CI actions by commit; ours use tags.
- 1.0: all of Level 2 (including a disclosure policy with a response time), an SBOM, and verification instructions. Reproducible builds are a bonus (my judgment).
- Level 3 needs approval by a human other than the author, so one owner with agents cannot claim it.

**8. Audit**
- Rauthy: NGI Zero Core grant; Radically Open Security tested from July 14 to August 22, 2025 and found [1 elevated, 3 low, 3 unrated](https://github.com/sebadob/rauthy/blob/main/assets/security_audit_report_v0.32.pdf). Nine more advisories followed on 2026-12-15, so an audit is a checkpoint, not proof.
- Price: OSTIF says [$30k to $200k](https://ostif.org/get-an-audit/) for a first audit. Cure53 spent [16 days on authentik](https://cure53.de/pentest-report_authentik.pdf). At $1,500 to $2,500 a day (a vendor's US range, seen in a search result only), that is $24k to $40k, my estimate.
- Funding:
  - NLnet: Core is [closed](https://nlnet.nl/core/). [Restack](https://nlnet.nl/restack/) closes January 3, 2027, 12:00 CET, but [bars AI-produced code](https://nlnet.nl/foundation/policies/generativeAI/2.0/) and wants a [European team](https://nlnet.nl/restack/eligibility/).
  - [GitHub Secure Open Source Fund](https://github.com/open-source/github-secure-open-source-fund): $10,000, rolling, needs shown adoption.
  - [NSF PESOSE](https://www.nsf.gov/funding/opportunities/pesose-pathways-enable-secure-open-source-ecosystems/nsf26-506/solicitation): March 2, 2027, US-owned small firms eligible, but needs a public product; its planning track wants 3 to 5 letters from outside users.
  - OSTIF helps find sponsors; its intake form is open.

**Gaps:** Radically Open Security's rates; whether Sovereign Tech takes US projects; full-run times for cargo-mutants.
