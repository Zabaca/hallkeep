# 27. A private trial with real apps

**Outcome:** Hallkeep signs its owner in to a Grafana, and then a second app, that are in daily use, while their old ways in go on working.

The wiring is the owner's and is not in this repository, which is public. What belongs here is what the trial taught: each fault as a fix with a test, and the docs for running on Kubernetes (`docs/running`): probes, a database role without the power to skip row security, where the key ring comes from, a rolling update, going back a version.

## Done when

- Signing in works after: a restart, two copies running, the database going away for ten seconds, a rolling update, and going back.
- Someone made to leave is out of both apps within five minutes.
- The database is restored from its backup into an empty place and signs someone in.
- A day of numbers: memory, processor, time for a sign-in, size of the database.
