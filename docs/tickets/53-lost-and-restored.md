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

## Result of 53a (2 January 2027)

**Built.** `docs/backups.md`, `hallkeep restored`, `scripts/rehearse-loss` (the judge `loss` in CI), refusal R76. No migration: all of it goes through walls that are there. What Home says after a restore, until an owner says that it is done, is a second pull request.

**Found.** `pg_dump` by Hallkeep's own login stops with an error. With `--enable-row-security` it ends well and the file has no rows, so the guide warns of that. The role that copies has `BYPASSRLS` and `pg_read_all_data`; it cannot write, and Hallkeep refuses to run as it. A full disk was called a fault in Hallkeep (500, `failed`); it is `database_unavailable` (503) now, and the log names the disk.

**Decided.**

- The command is refused while a role is connected that may change Hallkeep's tables, and names it. Not by Hallkeep's own role alone: a copy can serve by another login that switches to it, or as a superuser. A monitor that only reads and a `psql` do not stop it, unless they hold a table. It is not made safe beside a running Hallkeep, which could finish what it began.
- It locks what decides who gets in against readers too, and looks who is connected after that. So nobody can read what was alive between the look and the end, whether they start or come back.
- All agents' keys end, not only those that somebody names: a copy cannot tell a key that was ended since from one that was not. So do Hallkeep's signing keys, since one that was stolen and replaced would be published again.
- Work in the accounts of apps stops until somebody has read a new preview and agreed. Otherwise whoever left since would get their accounts back.
- Passkeys, passwords, second steps, roles and memberships stay, and so do the keys for SAML: without them nobody could get in, or apps would stop, and nobody knows which are wrong. The command says so, and the guide says how to look.
- Every table has a line that says what becomes of it after a restore, and a new one is red without.
- Each organization's log has only its own numbers.

**Seen by the rehearsal** (Postgres 18.7): a used code, a used refresh token, sessions from before and after the backup and an ended key are all refused after the command; whoever had left is a member again, as the command says, until they are ended once more. A copy killed by SIGKILL after 60 changes: each that was answered is there with its entry in the log. A clock that is five minutes wrong lets people into Hallkeep, and apps refuse its tokens, as run out or as from the future.

**Left.**

- Hallkeep does not send its audit log anywhere by itself. The guide says to take it out with `hallkeep audit --export`.
- An organization that was brought back since, and whose 30 days are over in the backup, is saved by a statement for a superuser in the guide, which a test runs. There is no command for it.
- The fresh agent that restores from the docs alone ("Done when") has not been done.

**After two readings (2 January 2027).** One restored by the guide alone, one read the code.

- A second run ends all that came since, once Hallkeep was used again. The guide said that it changes nothing.
- The public halves of the signing keys stay, as with every key that goes, so that an app's old ID token still says whom to sign out. They check nothing else.
- Functions of Hallkeep that write with its owner's rights are closed to every other role at each start, in databases from before too.
- A full disk is answered at once, with one line in the log. It was tried again for ten seconds.
- Keys are looked up at one moment, and that moment is now after the wait for this command and not before it.
- Whoever holds the audit log is named. The command waited ten seconds for them and then said that the database is away.
- A name that an app with SAML was told after the backup is free again. Tried: somebody else who has that address by now is let into the account. Hallkeep cannot know the name, so the command names the apps and the guide says what to look at.

## Result of 53a, Home (2 January 2027)

**Built.** Home says that Hallkeep was restored, when, the newest thing that the backup knew of, and what is left to look at, each with who can see to it and a link, until an owner says that it is done. `GET /restore` and `POST /restore/done` in the API. What came back is said once, in `core` (`CameAlong`), for the command, the API and Home. No migration: the restore and the owner's word are both entries of the organization's own log.

**Decided.**

- It is read by whoever may read the audit log (owner, admin, helper, auditor, and agents with such a role). The log says already that there was a restore, the list names nobody, and most of it is an admin's to mend: an owner alone with it would have to pass it on.
- Only an owner who is signed in says that it is done, as with ending an organization. No agent does, also not one with an owner's key, since only people know what happened after the backup.
- The certificate for SAML, outside logins, agents and accounts are on the list only where there is such a thing to look at now.

**Left.**

- It is said for as long as the audit log keeps the restore, which is 30 days at the least, and says until when. To keep that one entry for longer would change the function and the trigger by which the log ages, for a list that is of use in the first days.
- A customer's admin has no Home in the console, so a customer's organization has it in the API alone.
- No tool of the agents' server (MCP) reads it yet. An agent reads it by the API.

## Result of 53b, the first half: a lost key ring or signing key

`hallkeep key-ring lost` and `hallkeep signing-key new` do what the SQL in `docs/signing-key.md` did, and the guide leads through them. Changing ring keys and signing keys under load is a pull request of its own.

- **What is sealed** is in eleven columns, and `store`'s `lost_keys` goes through all of them. A test holds its list against the columns of the database, so a new one cannot be forgotten.
- **A wrong key ring** cannot be told from a lost one by the program. So a look names the ring keys that the database was used with, and a yes has to name exactly those. A script that was made for one key ring costs another nothing. The warning stands beside the command to be given, and a yes that names others is not told the right ones.
- **Beside a Hallkeep that serves** `key-ring lost` refuses: that one has the right key ring, and would seal more with it. What is connected is judged by the rule of 53a, by the same function (`who_is_in_the_way`): anything that may change the tables. It takes the tables first and looks after that. A name for copies that serve, as it was first, missed one behind a pooler and one of an older version.
- **A copy that starts at that moment** had no connection for some milliseconds after its last look at the key ring. It looks again now, over the connections that it keeps. The names of the missing ring keys are compared inside the transaction, and what was sealed since the look gives all of it up.
- `signing-key new` takes out only what does not open, so it may run beside one.
- **An authenticator app that is lost** keeps its place with a secret that nobody has. Without that row somebody would get in with a password alone.
- **The marks of ring keys** go with them, and the new one gets its mark in the same change: from then on the old key ring is the wrong one.
- **No migration:** the walls that were there reach everything. The commands do not bring a database up to date either, since it may be the wrong one. They say so and stop.
- **Organizations that have ended** are gone through as well, since they can be brought back.

## Result of 53b, the second half: changing them under load

`hallkeep` `changing_keys` runs two copies over one database, with something in front that sends each request to the next one that is there. Six people at a time get a code by mail, type it, open an app, and the app checks its token with the published keys. Each step goes to the other copy than the one before. Meanwhile each copy is restarted in turn.

- **A newer ring key**, added above the last line in both copies and then moved to the end: nobody fails. Put at the end at once, people get an error page, which is how the test shows that it would notice.
- **The signing keys** through a change: the next one is published, signs, and the one before is retired. Nobody fails, and what an app was given before still checks at both copies. The days between the steps are not waited for: the times in the database are moved.
- **The test takes a copy out of the front before it stops**, and puts it back when it has started. Without that, one of two runs had a refused connection. So the guide says it too.
- **Which copy has the newer ring key** nothing told. Each copy logs the names of its ring keys as it starts, and the guide says to look for them before the newer one goes to the end.
- The guide has the order of the steps now, which only `hallkeep key-ring new` said before.
- **Not in it:** passkeys, and a signing key that is taken out after its time.
