# 53. The database lost and restored, upgrades, going back

**Outcome:** the worst day is one that was rehearsed.

## Build

- `hallkeep backup` and `restore`, or the documented Postgres commands if those are enough: who may read every organization's rows, and how that role is kept apart from the program's own. The key ring is backed up apart, and the docs say what is lost without it.
- **Rehearsed by a script:** database gone; restored from an hour ago (codes used since then, sessions ended since then, people offboarded since then: what comes back to life, and how it is ended again); key ring lost; one copy of the program killed while it writes; clock wrong by five minutes; disk full.
- **After a restore** the program can be told so: all sessions, codes and refresh tokens end, and Home lists what the audit log's copy knows was done since.
- **Upgrades:** each migration runs while the old version serves; the old version still runs after it, for one version back. A test does it with load on.
- **A key for SAML that was replaced since the backup** signs again after a restore, and neither the page nor the restored log can know it. Apps that dropped its certificate let nobody in, and whoever stole it can sign in as anybody at those that still have it. The guide says how to look (the certificate that an app has against the one that signs) and to end it again.
- Changing the key ring and the signing keys, under load.
- **From 03, `first-key`:** a command for a signing key that does not open, and for a key ring that is lost for good. Today `docs/signing-key.md` has SQL for both, which `hallkeep` `keys::the_guide_leads_from_a_lost_key_ring_to_a_new_signing_key` runs. The command says what stops (whatever was signed for apps so far; with the ring also what else was sealed with it), asks first, takes the sealed values out that nothing opens any more, and writes to the audit log. It has to work while `serve` does not start.

- **From 40-3, an organization that was ended:** a copy from before its end has it open again. A copy from between its end and its way back has it ended, and `serve` removes it at the start when 30 days are over by then, which may be just what somebody restored the copy for. The rehearsal says how to look at an old copy without that.

## Three parts, each a pull request of its own (the lead, 2 January 2027)

| Part | What | Owns | Numbers |
|---|---|---|---|
| **53a** | Backup and restore by Postgres's own commands, as a guide (`docs/backups.md`): the role that reads every organization's rows, kept apart from the program's; the key ring apart. After a restore the program is told so by a command: sessions, codes, links and refresh tokens end, and what it cannot know (who was offboarded since, which key was replaced since, an organization near its end) is asked or shown, before anybody is let in. `scripts/rehearse-loss` does it all with a real database: gone and restored from an hour ago, a copy of the program killed as it writes, a clock that is wrong by five minutes, a disk that is full | `docs/backups.md`, the script, a new file each in `store`, `cli` and `hallkeep` | migration 0098 if it needs one; R76 |
| **53b** | The commands for a signing key that does not open and for a key ring that is lost for good (from 03 and `docs/signing-key.md`), which work while `serve` does not start; and changing the key ring and the signing keys under load | `keys`, `docs/signing-key.md`, a new file each in `store`, `cli` and `hallkeep` | migration 0099 if it needs one; R77 |
| **53c** | Upgrades: each migration runs while the old version serves, and the old version still runs after it, one version back, with load on | a script and the notes on updating | none |

No command of our own that copies the database: Postgres has good ones, and ours would be one more thing that can be wrong on the worst day. 53a and 53b go side by side, 53c after them.

## Done when

Each rehearsal is a script with its result, and a fresh agent did the restore from the docs alone.

## For the notes on updating

The lead adds a line here for each thing that somebody notices while an older copy still runs beside a new one.

- Letters with a code that shows an address can come some 13 s late (131).
- Looking at apps waits for about a tenth of a second while the wall on them is changed (0043, PR 135).
- Sign-in can take about a second longer once, while the columns for a first and a last name come (0036, PR 123).
- An older copy cannot send a sign-out letter to an app that kept its old id for somebody, and gives it up; move no app before all copies are new (0046, PR 148).

## Result of 53b, the first half: a lost key ring or signing key

`hallkeep key-ring lost` and `hallkeep signing-key new` do what the SQL in `docs/signing-key.md` did, and the guide leads through them. Changing ring keys and signing keys under load is a pull request of its own.

- **What is sealed** is in eleven columns, and `store`'s `lost_keys` goes through all of them. A test holds its list against the columns of the database, so a new one cannot be forgotten.
- **A wrong key ring** cannot be told from a lost one by the program. So a look names the ring keys that the database was used with, and a yes has to name exactly those. A script that was made for one key ring costs another nothing.
- **Beside a Hallkeep that serves** `key-ring lost` refuses: that one has the right key ring, and would seal more with it. It is known by the name of its connections, also under another login of the database. `signing-key new` takes out only what does not open, so it may run beside one.
- **An authenticator app that is lost** keeps its place with a secret that nobody has. Without that row somebody would get in with a password alone.
- **The marks of ring keys** go with them, and the new one gets its mark in the same change: from then on the old key ring is the wrong one.
- **No migration:** the walls that were there reach everything. The commands do not bring a database up to date either, since it may be the wrong one. They say so and stop.
- **Organizations that have ended** are gone through as well, since they can be brought back.

## Result of 53b, the second half: changing them under load

`hallkeep` `changing_keys` runs two copies over one database, with something in front that sends each request to the next one that is there. Six people at a time get a code by mail, type it, open an app, and the app checks its token with the published keys. Each step goes to the other copy than the one before. Meanwhile each copy is restarted in turn.

- **A newer ring key**, added above the last line in both copies and then moved to the end: nobody fails. Put at the end at once, people get an error page, which is how the test shows that it would notice.
- **The signing keys** through a change: the next one is published, signs, and the one before is retired. Nobody fails, and what an app was given before still checks at both copies. The days between the steps are not waited for: the times in the database are moved.
- Nothing in the program had to change. The guide has the order of the steps now, which only `hallkeep key-ring new` said before.
