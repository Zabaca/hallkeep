# 05b. An admin's changes never keep anyone from signing in

**Outcome:** however many changes one organization makes at once, or however long one of them hangs, everyone signs in as if nothing were happening.

**Why:** found by the second look at 05. All organizations share 10 database connections. Changes of one organization wait for each other while each holds a connection: with one stuck change and 12 behind it, a sign-in at another organization fails with `Busy` after 3 s, and 10 keys sending 99 changes each made 51 of 78 sign-ins fail. One admin key can make the other nine.

**Owns:** `Store::change`, `setup.rs` and `scope.rs` in `crates/store`, the settings for connections.

## Build

- A change waits **before** it takes a connection: one at a time for each organization in each copy of the program, with a limit on how many may wait and for how long, after which the answer is `database_busy` with `Retry-After`. The lock in the database stays, since there are several copies.
- **Connections kept for signing in** and for judging access that no change and no list can take. How many there are in all is a setting; the docs say how to choose it for the Postgres one has and for several copies.
- One organization cannot take all of what is there for changes either.
- Small, from the same review: `GET /api/v1/me` refuses a body like every other GET; `faults.truncate` in `problem.rs` and `FOR SHARE` in `enabled` each get a test that notices when they are gone, or go.

## Done when

Two tests that fail today pass: one stuck change with 50 waiting in A, and 10 keys of A sending 100 changes each, while people sign in at B and at A: none fails and none waits longer than a quarter of a second more than on a quiet server. With two copies of the program too. Numbers before and after are in the Result.
