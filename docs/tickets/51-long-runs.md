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

## Result of 51a: the nights of mutants

**The order** is one list, `tiers` in `scripts/mutants-night`: the store's access, sessions, walls, codes, tokens and limits; then the ways in and the decision itself; then the API's roles and approvals, and what the store keeps of who comes in from elsewhere; last a sample of pages, words, lists, the importer, accounts in other programs and the console's server part. A file that the list does not name is judged whole. Of the last tier one mutant in ten is judged, always the same ones, and each summary counts those that nobody judged. Since b218835 and with what is new below there are 12,184 mutants: 973, 3,580 and 2,448 to judge in the first three tiers, 491 of the last, and 4,675 left out. The 230 verdicts of the two nights before still count.

New among what is broken: the API's files on access, roles and approvals, the importer in `cli`, and the console's server part.

**Where the time went**, by the logs of 52857808628 and 53111079657:

| Of a machine's 180 minutes | Before | Now |
|---|---|---|
| To build | 5 | 5 |
| All 3,732 tests on the code as it is | 38 to 69 | not at once: see the trial below |
| A call of nextest for each file, before the first mutant | 2 to 4 | none |
| A mutant that a test notices | 16 to 90 s to build all crates, 2 to 84 s of tests | its own crate alone first. On a busy Mac `signin` built in 5 s where all took 32, `core` in 5 where all took 59, `store` in 26 where all took 38 |
| A mutant that no test notices | 24 to 40 minutes | the same, but only at the very end, when the tests nearby are done with every mutant |

**What a verdict rests on.** `near`: no test of its own crate notices it (of `store` and `hallkeep`, which have many, those named after its file), and none of `hallkeep` named after its file or crate; the others are not asked yet. It is told at once in these words. `missed`: no test there is notices it. In the last tier `near` is the last word.

**The trial.** After each turn of a file the code as it is is built as the mutants were, and asked by the tests that had begun when one of them was caught, in the same order and together. If it does not build or one of them fails, nothing that the turn says is caught or does not compile counts, the summary names it, and the night is red. That costs about one more mutant for each turn: one build, and the tests of the slowest that was caught. On a busy Mac 333 tests in 225 s, where that mutant had taken 242. By the builds and tests of 53245713542 it is about a minute for a turn, some 8 of the 70 minutes that a machine judged there; not measured on GitHub.

**What the nights told wrongly.** Six of the nine that "never ended" on 1 January were most likely plain survivors: `no_route_reaches_another_organization` takes more than the five minutes that a test had, also on the code as it is, so each survivor looked endless. It has twenty now. And that night's summary was never shown: the list of what was left made it larger than the 1,024 KB that GitHub takes. It now counts what is left.

**Red** is a survivor that nobody has told, or a night that broke. Told is what an earlier night told, also when its line has moved.

**The forecast** stands at the top of each run's summary, and `scripts/mutants-night plan 4` prints it here. Without times of its own it says 156 hours of machines for the tests nearby, which is 15 nights of four machines, and then 449 hours, 43 nights, for what those do not notice. Both are guesses from the runs so far (75 s a mutant, one in nine left over, 35 minutes for each of those). From the first night on it counts with what each crate took. Four machines stay: the owner's other repositories share the twenty.

**Left.** The turn of all other tests was begun here and ended by hand after some 270 of 2,368 tests, since no run here has more than 200, so a whole one has still to be seen in a night. A mutant whose file changed is judged again, also when its own lines did not change, and stage 6 changes the files of the first tier each day.

**The run by hand**, 53245713542, two machines for 90 minutes, on the code before the trial was changed. **None of its 106 verdicts (54 caught, 40 that do not compile, 12 `near`) counts.** They are only in the artifact `mutants-judged` of the branch, 18447621705, which `main` does not read; the 230 on `main` are not touched.

- **The order held:** `access`, `agent_sign_ins`, `grants`, `sessions`, `signin` and then `scope` of the store, and nothing else.
- **The forecast did not.** The tests nearby took 37 s for a mutant of the store, where 75 was the guess, so the first tier is nearer to 10 hours than to 20. But they left 12 of 106, one in nine, where one in twenty was the guess, and each of those takes half an hour at the end. So that part more than doubled.
- **What was cut off went on.** `timeout` there ended the script and not `cargo mutants`, which broke lines in the code while that was tried as it is: one machine judged nothing, and the other blamed a test. Now a run ends with all that it started.
- **Much of the second turn is for nothing:** for `sessions` there is no test in `hallkeep` of that name, and each of its 17 mutants that went there was built, for 30 to 110 s, and met none.
