# 51. The long runs

**Outcome:** what takes hours runs every week without anyone thinking of it, and says when something broke.

## Build

- Weekly in CI: every fuzz target for an hour (kept inputs in the repository's cache), all mutants of `core`, `keys`, `store`, `oidc`, `saml`, `front-check`, `signin` and, for the first time, `api` and `cli`; every conformance plan; the containers of 32, 33, 35 and 36; dependencies and their advisories, `samael`'s issues; browser journeys in three browsers; upgrades from each earlier version.
- One result: a page with what ran, what failed, since when. A failure opens an issue once, not weekly.
- "Caught" does not say by what: a test that fails for another reason counts too (it did, 11 times in 174 for `signin`). The weekly run uses `--cargo-test-arg=--no-fail-fast` and lists each mutant that only one test in another crate noticed, for a look.
- A survivor or a crash gets a test, or a line that says why not.
- Everything can be run by hand with one command, on a Mac too.
- **The nights cannot catch up as they are.** The first that judged as it should (52857808628, 30 December 2026: four machines, three hours each) judged 119 of 11,023 mutants since b218835: 107 caught, 11 that do not build, one out of time, none that survived. That is some 90 nights for what stages 2 to 5 brought, in the order of the alphabet, so `authentik` first. A mutant takes 2 to 3 minutes, and one that the tests of its own file miss 25 to 42, since all tests of the crate and of those built on it follow. So: first what decides who gets in (`store`'s access, sessions and walls, `signin`, `oidc`, `keys`, `saml`, `front-check`), and of the rest a sample; tests of one crate for a mutant, not all that is built on it; and say beforehand how many hours of machines the whole takes.

## Done when

It ran once in full, and its findings are fixed or listed with their reason.
