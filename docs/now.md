# Now

**Lead: after a compaction read [your rules](../.claude/agents/lead.md) before anything else,** "A finding: now or later" above all. Rewritten by the lead at each step; git wins where they disagree. What stood here before is in its history (`git log -p docs/now.md`).

**STAGES 1 TO 5 ARE ON `main` since 30 December 2026 (6c4c265). STAGE 6 HAS BEGUN:** the owner on 1 January 2027, "lets proceed with 6".

**How stage 6 goes**
1. **The first wave of attackers (areas 1, 2, 3 and 6) is over,** and `later.md` is sorted. **Now:** the mends, pieces of the sorted list, and 51a.
2. **Then** the attackers of 4, 5 and 7, as the first end (about six `target` folders at once), with 52 and 53.
3. What attackers find and blocks is mended at once by builders who did not write the part, and the same attacker looks again. What they find stands in `../hallkeep-wt/attack/`, **never here before its mend is on `main`**. What of `later.md` is worth it goes by area, in pieces under 1,500 lines, after the blocking ones of that area.
4. 54 when the finds are mended, 55 after it, then 60.

**In flight** (agents by name; worktrees `../hallkeep-wt/attack-<n>`)

| What | Agent | Where |
|---|---|---|
| 50, area 1: sign-in, passwords, recovery, sessions (one pass; its claims not checked yet) | hk-attack-1: resting | `attack/1-*.md` |
| 50, area 2: OpenID Connect (done; not driven: what an app insists on by `claims`, `packages/js`, `examples/app`) | hk-attack-2: resting | `attack/2-*.md` |
| 50, area 3: walls, API, keys, agents, MCP (one pass; its claims not checked yet) | hk-attack-3: resting | `attack/3-*.md` |
| 50, area 6: provisioning, outgoing requests, outside logins, sign-up (one pass; its claims not checked yet) | hk-attack-6b: resting | `attack/6b-*.md` |
| 51a: the nights of mutants: on `main` (PR 281) since 2 January | done | each morning read the night's summary; about 15 nights for the first round |
| `later.md`, sorted by area | hk-later: done | `lists/later-by-area.md` |
| Mending 687, 755 (first half) | nobody | PR 279, **held**: both readers said no; waits on the owner |
| A small one after PR 303 | hk-piece-9: done | PR 312 at 7eec2a853 after its round, with hk-r303-b again |
| Tests that are red by chance | hk-piece-25 | PR 311 (branch `tests-by-chance`): one point in its first round, then hk-r297-b |
| The first weighted night of mutants | hk-piece-25 | branch `mutants-night-1`, tests alone; one reader |
| A certificate whose key somebody else may have is marked on its login, at any time | hk-piece-20 | branch `known-key-marked`; hk-r305-a and hk-r305-b |
| 53a: backup, restore and what comes after one | hk-53a | PR 316 at 77eae0aeb: hk-r316-b got through by the guide and holds it for one sentence in it; hk-r305-a still reads; then one round (letter `53a-restored.md`). Home's part is a second pull request, branch `53a-home` |
| 53b: a lost key ring or signing key, by commands | hk-piece-17 | PR 314: hk-r306-b says yes, hk-r303-a no; one fix round (letter `53b-round.md`), then both again. Goes in after PR 316 |
| 53b, second half: changing keys under load | hk-piece-17 | PR 315, on PR 314: hk-r306-a says yes to 56b7ba998; four small points with the join of PR 314's round (letter `53b-under-load.md`), then a short look |
| 52a: numbers beside authentik, the script and the table; 52b (what stands out, mended) after it | hk-piece-10 | branch `52a-numbers`, measured on a machine of GitHub's; one reader |
| Next, as builders are free: 24 (with 54); 2 and 19 once PR 279 is decided | nobody | |

**Attack gaps the first wave named, for a later pass (not confirmed holes)**: area 1's runtime sign-in flows (password and second step, emailed code, recovery, TOTP replay, last-passkey removal, step-up) were read and rest on the `means.rs` refusal suite, not driven alone; area 6's slower outside-login starving sign-ins (stage-6 letter item 1, the more severe, not reproduced in budget, gated because only we set outside logins until 4b/41) and the authentik importer (read only); the front-check proxy path-normalising (area 4's, leads in `../hallkeep-wt/attack/notes-for-later-waves.md`).

**Areas 1, 2, 3 and 6 of 50 had their pass, which stands as it is** (the owner, 2 January: nothing is run again). Their reports are as the attackers wrote them and nobody checked them; the honest list says so, and `docs/security/tried.md` too when it is written.

**The list for later, sorted (hk-later, 2 January)** in `../hallkeep-wt/lists/later-by-area.md`: 803 rows, 5 strong (being mended), 179 worth mending in 27 pieces, 68 for the honest list, 26 said twice, 22 gone, 503 dropped. The 27 pieces are a queue, drawn from only as worktrees free (about six at once); the blocking finds of an area go before its pieces. No piece starts before the branch it may clash with is in: 2 after `agents-and-lost-tokens`, 7 after `leaver-left-open`, 19 after both. Each builder first makes the fault happen, since nothing here was run. 688 (an account turned on again in an app stays open) may be a mend, not the honest list; 504 heads piece 20, 382 heads piece 17.

**Beside it**
1. `main`: green in all there is at 6356bade8 (53300044799, 2 January; PRs 304, 307 and 308 in it). The ones after it judge PRs 303, 305, 306, 309 and 313.
2. The nights of mutants judge what decides who gets in first, since PR 281 (2 January); about 15 nights for the first round. **A red one means something now:** a survivor that nobody was told of, which gets a test or a row, or a night that broke.
3. Each morning both nights: `gh run list --workflow fuzz.yml`, `--workflow mutants.yml`. A find is opened with the command in the run's summary, privately, and mended by letter only. **A fuzz round's job is green whatever it finds: only `end` says.**

**Waits on the owner**
- The landing page stays private until the owner says otherwise (31 December); nobody asks again.
- Later: one person who tries Google and GitHub as a login for customers (`KnownServer::TRIED` is empty).

**The private trial (27)** runs 914fc25 since 01:14 UTC, 31 December, with a real Grafana beside its old ways in: 58 migrations at once, tried on a copy of its database first, 22 s, and no call unanswered. No migration that is on `main` may change any more. It may call nothing outside and has no mail server, so logins by other servers, accounts in other apps and letters cannot be tried there yet.

**Numbers, given out by the lead here and nowhere else.** Migrations on `main`: to 0034, 0036 to 0074, 0076 to 0097 (0013, 0035 and 0075 stay empty). **Next free: 0100** (0098 is 53a's, 0099 is 53b's, if they need one) (0095 is PR 303's: an index on `jobs`; 0096 is piece 22's: keys of certificates that are not taken again; 0097 is PR 300's: which app an owner said is the same one). A version never begins at 1 again. Two that make one function anew go one on the other, and the higher number is the later one. One that makes a table with something of an organization in it makes the two policies for removal as well (0050 names the tables up to 0049 only) and gives it a line in `TABLES` of `ending.rs`. Refusals: **next free R78** (R74 is on `main`, R75 stands in PR 279, R76 is 53a's, R77 is 53b's).

**What a login by a customer's SAML rests on (45).** A change to `crates/saml`, `fuzz`, `Cargo.toml` or the lock files makes these hours count for the state before it: `saml_answer` 58.5 million inputs, `saml_signed` 10 million, `saml_their_metadata` 208 million (fuzz 52679018551 and 52763829744), none with a find, and `xmlsec1` hashed the very bytes that were read in all 704 answers that were taken. Before the first release with it: an older copy that still serves does not know the rules of the switch, so none is turned on until every copy is new.

**To keep in mind**
- A failed browser test leaves its recording (`gh run download <run> -n failures-<n>`). Look at the evidence first: of five that were red once in one day, four had a cause, and one was a real fault in Safari.
- `journeys/asking.spec.ts:155` can be red by chance until its row in `later.md` is mended: a line of the console moves under the hand (`agents/Narrow.tsx`).
- Red once, cause not known: `onward.spec.ts:209` in Firefox (the browser went away while Playwright closed the context; 130 runs were green), and `console.spec.ts:74`, which hung for 30 s.
- A test that takes turns until none is left has an end of its own (`all_turns`, `until`, `within_a_minute` in `store/src/testing.rs`), and `scripts/guarded` ends one that takes too much memory: on 26 December one took 180 GB and the machine with it.
- The claim `organization` costs one warning in the OpenID suite, kept on purpose, since many apps read only the ID token.
- Borne, and in [the honest list](tickets/60-hand-over.md): listening closely over days can tell whether an address is known.
- All specs to the end are written; one is brought up to date before its builder starts.
- When GitHub calls a pull request a conflict and git sees none (two merge bases), `main` is joined by `git merge-tree` and `git commit-tree`.

**The lead's own things** are outside the repository in `../hallkeep-wt`: `lead-tools/` (before a push, joins, merges, the watch for red checks, the progress page's words) and `letters/` (what may not stand here yet, stage 6's among it). The branch `45i-signs` holds the mend of a row and stays.
