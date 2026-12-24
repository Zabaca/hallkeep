# 53. The database lost and restored, upgrades, going back

**Outcome:** the worst day is one that was rehearsed.

## Build

- `hallkeep backup` and `restore`, or the documented Postgres commands if those are enough: who may read every organization's rows, and how that role is kept apart from the program's own. The key ring is backed up apart, and the docs say what is lost without it.
- **Rehearsed by a script:** database gone; restored from an hour ago (codes used since then, sessions ended since then, people offboarded since then: what comes back to life, and how it is ended again); key ring lost; one copy of the program killed while it writes; clock wrong by five minutes; disk full.
- **After a restore** the program can be told so: all sessions, codes and refresh tokens end, and Home lists what the audit log's copy knows was done since.
- **Upgrades:** each migration runs while the old version serves; the old version still runs after it, for one version back. A test does it with load on.
- Changing the key ring and the signing keys, under load.

## Done when

Each rehearsal is a script with its result, and a fresh agent did the restore from the docs alone.
