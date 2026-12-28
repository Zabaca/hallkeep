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

## Done when

Each rehearsal is a script with its result, and a fresh agent did the restore from the docs alone.

## For the notes on updating

The lead adds a line here for each thing that somebody notices while an older copy still runs beside a new one.

- Letters with a code that shows an address can come some 13 s late (131).
- Looking at apps waits for about a tenth of a second while the wall on them is changed (0043, PR 135).
- Sign-in can take about a second longer once, while the columns for a first and a last name come (0036, PR 123).
- An older copy cannot send a sign-out letter to an app that kept its old id for somebody, and gives it up; move no app before all copies are new (0046, PR 148).
