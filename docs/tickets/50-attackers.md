# 50. Attackers, one for each area

**Outcome:** what a patient stranger would find has been found by us.

## How

Seven agents, each with the code, the running program and `docs/refusals.md`, and without the builders' or reviewers' notes. Each gets one area and a day's worth of tries: (1) sign-in, passwords, recovery, sessions; (2) OpenID Connect; (3) organizations' walls, the API, keys, agents and MCP, with text that tries to talk an agent into something; (4) the front check behind four proxies; (5) SAML, both sides; (6) provisioning, outgoing requests, outside logins, sign-up; (7) the console, the pages, the image, the build and its dependencies.

- The advisories that nine other login servers published in three years (309 on 2026-12-23, and what came since) are divided among them. For each: does it apply here, and which test shows that it does not?
- A finding is a program that shows it. Blocking is as in `reviewer.md`.
- Builders who did not write the part fix it, with a test that fails first. The attacker looks once more.
- What was tried and held is written down as well, by area, in `docs/security/tried.md`.

- `docs/later.md` is worked through beside it: each line is mended, or goes to the honest list with its price.

## Done when

No blocking finding is open, or it is on the owner's list with the part switched off.
