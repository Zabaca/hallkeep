# Beside authentik

Taken with `scripts/numbers` on 2027-01-02, on one machine of GitHub's: 4 processors of an AMD EPYC 7763, 16.8 GB, x86-64, Linux 7.0, Docker 29.4.2, Compose 5.1.3. The two never ran at once. Each was measured three times, by turns: a cell has the middle one, and in brackets the lowest and the highest.

| | Hallkeep | authentik |
|---|---|---|
| Version | commit `2fa67e4631`, the image that `Dockerfile` builds | 2026.11.1, its image by the digest in the script |
| Set up by | [`compose.yaml`](../compose.yaml): one program, PostgreSQL 18.7 | [its compose file](https://docs.goauthentik.io/compose.yml): server, worker, PostgreSQL 16.16 |
| In front | Caddy 2.11.9 | Caddy 2.11.9 |
| Filled with | 1,000 people (and once 100,000), 50 apps that sign in with OIDC, one group with everybody that has access to all, one app behind the front check | the same, by its own API |

To take them again, on a Linux machine with Docker, python3, 4 processors and 8 GB, where nothing else is at work (the head of the script says what else it needs). It takes some 100 minutes, and leaves the table in `target/numbers/table.md` and each single value in `results.jsonl`:

```
scripts/numbers
```

Or on GitHub, by hand: the workflow `numbers`.

**What was set beyond the two documents.** For both: no port of the machine, the proxy inside the network with a certificate of its own, and that proxy trusted to say who is asking. For authentik nothing else: `PG_PASS` and `AUTHENTIK_SECRET_KEY` are made as its documentation says. For Hallkeep: no second step, since authentik asks no more than a password of somebody who set up nothing else. The owner's address is marked as verified, as there is no mail. The people are written into the database, since the API makes none, and all have the password hash that Hallkeep made for the owner.

## Memory of both

MB are millions of bytes. The program is `hallkeep serve`, and for authentik its server and its worker together. The database is PostgreSQL, named apart.

| | Hallkeep, 1,000 | authentik, 1,000 | Hallkeep, 100,000 |
|---|---|---|---|
| At rest, program (PSS) | 71 (70 to 71) | 472 (471 to 524) | 70 (70 to 72) |
| At rest, database (PSS) | 188 (177 to 189) | 83 (83 to 84) | 225 (224 to 228) |
| At rest, both (PSS) | 258 (248 to 260) | 555 (555 to 607) | 296 (294 to 300) |
| At rest, program (cgroup) | 31 (30 to 32) | 419 (418 to 471) | 30 (30 to 32) |
| At rest, database (cgroup) | 173 (161 to 173) | 80 (79 to 80) | 210 (209 to 213) |
| At rest, both (cgroup) | 203 (192 to 205) | 498 (497 to 550) | 241 (239 to 244) |
| Most with passwords, program (PSS) | 91 (90 to 91) | 601 (600 to 602) | 90 (90 to 91) |
| Most with passwords, database (PSS) | 212 (211 to 213) | 109 (107 to 113) | 295 (295 to 295) |
| Most with sessions, program (PSS) | 91 (90 to 91) | 638 (635 to 644) | 90 (90 to 91) |
| Most with sessions, database (PSS) | 224 (223 to 226) | 139 (138 to 140) | 309 (309 to 311) |

"At rest" is three minutes after a new start with everything filled and one sign-in after another for some seconds. "Most" is the most that was read during a minute of the sign-ins below.

- **PSS** is what each process holds, a page that several share split among them, the program's own file with it. **cgroup** is what Linux counts for the container without the files it can drop, which is what `docker stats` shows.
- The plan's goal is under 100 MB at rest for the program: Hallkeep's holds 71 MB by PSS and 31 by cgroup.
- The database's figure goes by how many connections the program keeps. After sign-ins and the console, each that Hallkeep kept idle held some 20 MB, and each of authentik's 2 to 12 MB.
- Not said: what is held after a day of work, with many connections open, or while a large file is planned or exported. [Memory](#memory), further down, has seen 300 MB then.

## The images

| Image | MB of files | MB packed (gzip) |
|---|---|---|
| Hallkeep | 128 | 45 |
| authentik (server and worker) | 1,453 | 396 |
| Hallkeep's database, `postgres:18.7-alpine` | 319 | 119 |
| authentik's database, `postgres:16-alpine` | 309 | 115 |

The files of the image as one tar (`docker export`), and that packed. Not said: what a pull moves, which goes layer by layer, nor what an image shares with others that are there. Hallkeep's is built from the checkout and is not a release.

## From start to the first sign-in

| Seconds | Hallkeep, 1,000 | authentik, 1,000 | Hallkeep, 100,000 |
|---|---|---|---|
| Until it answers | 4.9 (4.9 to 4.9) | 116.9 (110.3 to 128.0) | 4.9 (4.9 to 5.0) |
| Until the first person is signed in | 6.3 (6.3 to 6.4) | 120.4 (113.3 to 131.4) | 6.3 (6.3 to 6.4) |

From `docker compose up` with the images there and nothing else, to a browser that has gone through the setup page. It is filled in by a script, so a person takes longer with both. Not said: the time to fetch the images, and how long a later start takes. A first start of authentik sets up its database and its usual flows. The 100,000 are filled in after this, so their column is a third measurement of an empty Hallkeep.

## Sign-ins in a second, on one processor

The server and its database are held to one processor together. The proxy and what asks have the other three, and in every turn the one processor was full. Nothing failed.

A sign-in is a person who opens an app and gets its tokens. **With a password** they are new each time. **With a session** they are signed in already: one request for a code, one for the tokens, and nothing is hashed.

| | Hallkeep, 1,000 | authentik, 1,000 | Hallkeep, 100,000 |
|---|---|---|---|
| With a password, in a second | 12.4 (12.3 to 12.5) | 1.0 (0.9 to 1.0) | 12.2 (11.5 to 12.6) |
| half within, ms | 641 (641 to 650) | 8,422 (8,385 to 8,572) | 661 (632 to 694) |
| 95 of 100 within, ms | 762 (748 to 769) | 11,534 (9,207 to 15,114) | 773 (743 to 822) |
| of the processor, the database | 0.62 | 0.46 | 0.62 |
| requests for one | 6 | 10 | 6 |
| With a session, in a second | 16.4 (16.2 to 16.5) | 5.3 (4.8 to 5.3) | 15.8 (15.8 to 16.5) |
| half within, ms | 957 (956 to 963) | 2,946 (2,911 to 3,301) | 989 (958 to 992) |
| 95 of 100 within, ms | 1,213 (1,197 to 1,247) | 3,725 (3,362 to 3,795) | 1,240 (1,173 to 1,258) |
| of the processor, the database | 0.90 | 0.55 | 0.90 |
| requests for one | 2 | 2 | 2 |

- **The passwords are not hashed alike,** so the rows with a password say little about the two programs. Hallkeep's hash is argon2id with 19 MiB and 2 passes (`$argon2id$v=19$m=19456,t=2,p=1`), authentik's PBKDF2 with SHA-256 and 1,000,000 rounds (`pbkdf2_sha256$1000000`). Go by the rows with a session.
- With a session, one sign-in of Hallkeep's took some 55 ms of the processor in its database and 6 ms in the program. One of authentik's took some 100 ms in the database and 85 ms in the program.
- The times are those of 8 (password) and 16 (session) who ask again as soon as they are answered, so they are mostly waiting for one another, and say nothing of how long one sign-in takes on its own.
- authentik is asked as its own sign-in page asks it, without loading that page's files.
- Not said: what more processors give, either of them. authentik has settings for more workers, which were left as they come. Refresh tokens, SAML and passkeys were not measured.

## The front check

| ms, in the middle of 2,000 | Hallkeep, 1,000 | authentik, 1,000 | Hallkeep, 100,000 |
|---|---|---|---|
| A request through the front check | 10.38 (10.25 to 10.44) | 11.61 (11.45 to 11.70) | 10.49 (10.10 to 10.92) |
| The same without it | 0.46 (0.46 to 0.46) | 0.55 (0.50 to 0.55) | 0.47 (0.46 to 0.47) |
| What it adds | 9.92 (9.79 to 9.98) | 11.05 (10.95 to 11.14) | 10.02 (9.64 to 10.46) |

One person with a session, one request after another, over one connection, to the same app through the same Caddy with the check and without, all processors free. Caddy asks Hallkeep at `/front-check/caddy`, and authentik at its embedded outpost, each as its documentation has it. Not said: how many requests in a second it bears, or what it adds while much else is asked.

## The admin page

| | Hallkeep, 1,000 | authentik, 1,000 | Hallkeep, 100,000 |
|---|---|---|---|
| Apps: seconds until one can be read | 0.92 (0.90 to 0.92) | 1.18 (1.12 to 1.55) | 0.92 (0.91 to 0.94) |
| Apps: kB sent, requests | 237, 26 | 1,265, 221 | 237, 26 |
| People: seconds until one can be read | 0.95 (0.87 to 0.96) | 1.55 (1.54 to 1.60) | 0.93 (0.89 to 0.96) |
| People: kB sent, requests | 228, 37 | 1,183, 232 | 228, 37 |

An admin who is signed in opens the list in a browser with an empty cache, on the machine itself, so the network costs nothing: on a slow line the kB and the requests count for more than the seconds here. A kB is 1,000 bytes, as they were received.

## Where authentik is better

Its database holds less: 83 MB at rest against 188 (225 with 100,000 people), 109 under sign-ins with a password against 212 (295), and 139 with a session against 224 (309). Its database image is a little smaller: 309 MB against 319. In nothing else measured here did it come out ahead.

## How far to trust it

The whole script was run a second time, on another of GitHub's machines with the same processor, from the same commit. Of the middle values in the tables above, each came within 8 % of the one here, but two: authentik's 95 of 100 with a password (15.6 s against 11.5) and its apps page (1.56 s against 1.18). Both of these spread widely within one run too.

Times go by the processor. On another kind, set the two columns of one run beside each other, not a run beside this page.

# What a large database costs

Made and measured with `scripts/large` (2026-12-27): 100,000 people, 5,000 organizations, 1,000,000 sessions and 2,000,000 entries of the log. One organization has 40,000 people and a third of the log, one person belongs to 300 organizations, and one app is open to 2,000.

Each cell is the time in the middle of nine, in milliseconds, and the rows that were read, with those of the walls. The calls that change something were timed one to five times. The times are from a Mac on which others were working, in a container with 4 GB of memory, and can be off by a factor of two. The rows are what to go by. `Small` has 200 people in 6 organizations.

Postgres plans by what it counted. **Counted**: just now. **Not yet**: nothing was counted, as right after a large import. **Old**: it goes by the counts of the small database.

What is too long or goes too far, and why, is in [ticket 40](tickets/40-contract-for-stage-5.md), under 40c. Not measured: a disk that is cold, and how long making a plan from a file takes. The front check is asked by somebody who is turned away on the large one for want of a second step, so a request that it lets through is not measured there. The call with an agent's key looks the key up twice, and a request does it once.

## Who gets in

`decide_access` was timed three times over, the states one after the other. In the middle it took 4.0 ms on the small database, 7.0 counted, 7.9 not yet and 4.2 old: 1.8, 2.0 and 1.1 times the small one. Single turns went up to 2.4 times, on a Mac that was busy. It reads fewer rows than on the small one. For somebody in 300 organizations it takes four to eight times as long.

These were turns on a busy machine. Asked 250 times each, with Postgres splitting the time, it is 4.4 ms on the large database against 3.4 on the small one, in the middle: **1.3 times** (PR 119's review).

## Mended by it

| Call | Before | After |
|---|---|---|
| a request with an agent's key | 38.2 / 81,313 | 7.7 / 1,315 |
| keys: first page | 803.5 / 2,004,103 | 12.3 / 4,153 |
| agents: first page | too long | 24.8 / 15,551 |
| what waits for a yes | 21.7 / 40,151 | 3.2 / 201 |
| the whole organization, for a file | 225.9 / 407,116 | 222.8 / 362,203 |
| somebody leaves | 228.7 / 1,211,822 | 166.1 / 91,290 |
| sweep: what is over, again | 145.6 / 380,242 | 150.2 / 50,565 |

Two rules came of it, and tests hold them:

- Behind a wall Postgres uses no index for `id = coalesce(a, b)`, nor for `at > a.changed - interval '1 hour'` where `a.changed` is a column. The value is worked out first, in a `LATERAL` or a subquery of its own with `OFFSET 0`.
- Whoever is looked up by an id is looked up by the id alone, and their organization is compared after. With old counts Postgres goes through everybody in the organization otherwise.

One question became slower with its mend (found by the review of PR 152): who cannot open an app that was given to all 400 groups of the organization takes 1.2 to 1.6 s, and 1.0 to 1.1 s before. The limit of a second is for each statement, and this takes some 80, of which one that was measured by itself took 10 ms.

One night a week `scripts/large check remove` compares the rows with `scripts/large.rows`, and removes an organization of 100,000 people that has ended.

## The wall on apps (40b, migration 0043)

Whether a person reaches an app is looked up by the organizations they belong to, and no longer in all 17,379 openings of apps to organizations. Measured with one program on the same data, where only the walls were exchanged:

| Call, counted | Before | After |
|---|---|---|
| open an app: decide and give a code | 81.7 / 174,757 | 19.7 / 3,966 |
| open an app: code taken | 18.4 / 17,428 | 9.7 / 349 |
| refresh | 55.7 / 121,745 | 12.2 / 155 |
| front check: each request | 23.2 / 18,224 | 19.6 / 1,144 |
| home | 17.3 / 17,798 | 6.0 / 719 |
| home, 300 organizations | 31.2 / 32,089 | 23.3 / 16,288 |
| own sessions | 335.8 / 730,443 | 20.0 / 13,125 |
| own sessions of somebody with many | 177.9 / 384,730 | 41.4 / 52,909 |

It is the same with counts that are missing or old. In a small database a person who belongs to all six organizations has more rows read for their own sessions than before (11,899 against 5,149), in no more time. The first page of access requests reads 2,610 rows and not 504 while nothing has been counted yet: Postgres then takes another way through it.

Where an organization names owners who come in without its outside login (ticket 44, part 5), a session by its cookie goes through 156 rows in place of 8, so every page does. Where none does, it is as below.

## All calls

| Call | Small | Counted | Not yet | Old |
|---|---|---|---|---|
| sign in: a try is counted | 2.3 / 0 | 5.7 / 0 | 8.3 / 0 | 3.4 / 0 |
| sign in: password of an address | 2.0 / 132 | 1.6 / 4 | 6.6 / 4 | 2.8 / 4 |
| sign in: password of nobody | 1.8 / 129 | 1.3 / 0 | 6.5 / 0 | 2.1 / 0 |
| sign in: passkeys of a person | 1.8 / 1 | 1.2 / 1 | 3.3 / 1 | 1.8 / 1 |
| sign in: a session begins | 5.6 / 14 | 9.6 / 8 | 14.9 / 8 | 4.9 / 8 |
| sign in: a session begins, 300 organizations | 4.9 / 53 | 5.9 / 905 | 10.4 / 905 | 4.3 / 5,605 |
| session by its cookie | 5.5 / 8 | 2.4 / 8 | 8.1 / 8 | 2.9 / 8 |
| decide_access | 4.0 / 902 | 4.6 / 589 | 10.1 / 199 | 3.9 / 687 |
| decide_access, 300 organizations | 3.9 / 3,003 | 17.7 / 13,870 | 31.6 / 14,170 | 13.2 / 15,387 |
| decide_access, app of 2,000 organizations | 4.3 / 1,019 | 2.9 / 105 | 24.8 / 72 | 2.4 / 86 |
| open an app: app by its client id | 3.0 / 136 | 1.5 / 95 | 10.0 / 3 | 1.5 / 95 |
| open an app: decide and give a code | 10.2 / 2,060 | 19.7 / 3,966 | 14.7 / 3,576 | 17.4 / 4,064 |
| open an app: code taken | 5.9 / 245 | 9.7 / 349 | 7.2 / 349 | 12.2 / 349 |
| refresh | 8.7 / 1,295 | 12.2 / 155 | 9.2 / 146 | 12.4 / 747 |
| front check: each request | 9.0 / 1,205 | 19.6 / 1,144 | 9.6 / 664 | 9.3 / 1,584 |
| a request with an agent's key | 10.2 / 971 | 7.7 / 1,315 | 10.5 / 1,315 | 8.9 / 1,215 |
| home | 4.8 / 1,213 | 6.0 / 719 | 5.4 / 723 | 4.7 / 719 |
| home, 300 organizations | 5.1 / 5,731 | 23.3 / 16,288 | 22.8 / 17,488 | 27.0 / 25,389 |
| own sessions | 25.4 / 6,438 | 20.0 / 13,125 | 28.1 / 13,124 | 23.8 / 13,125 |
| own sessions of somebody with many | 16.7 / 11,899 | 41.4 / 52,909 | 50.0 / 52,908 | 48.8 / 57,609 |
| people: first page | 6.5 / 744 | 38.5 / 41,065 | 54.4 / 81,010 | 27.5 / 41,065 |
| people: page in the middle | 6.0 / 569 | 28.6 / 41,064 | 41.9 / 61,009 | 27.5 / 41,064 |
| people: a name | 6.2 / 384 | 39.7 / 93,985 | 67.1 / 173,290 | 47.1 / 93,985 |
| people: one letter | 7.9 / 1,004 | 36.3 / 117,873 | 67.8 / 234,420 | 36.6 / 117,873 |
| people: nobody of that name | 5.0 / 318 | 77.3 / 156,706 | 62.6 / 156,706 | 84.8 / 156,706 |
| people: by address | 7.1 / 24 | 5.6 / 316 | 6.3 / 316 | 6.7 / 316 |
| people: of a group of everybody | 9.1 / 900 | 62.5 / 117,769 | 156.0 / 157,714 | 80.0 / 117,769 |
| a person | 3.5 / 155 | 3.9 / 315 | 3.9 / 315 | 4.7 / 315 |
| a person, with what is known of them | 2.5 / 11 | 1.9 / 1 | 1.7 / 1 | 2.8 / 1 |
| what somebody can open | 9.1 / 1,053 | 16.2 / 17,192 | 28.0 / 16,800 | 42.4 / 77,559 |
| who can open an app of everybody | 18.8 / 654 | 18.9 / 18,062 | 13.6 / 7,725 | 35.8 / 73,997 |
| who cannot open an app of everybody | 24.6 / 776 | 245.7 / 95,219 | 218.6 / 84,119 | 224.6 / 318,927 |
| groups: first page | 2.3 / 13 | 2.0 / 51 | 5.5 / 400 | 2.1 / 51 |
| apps: first page | 3.0 / 816 | 2.5 / 3,217 | 7.9 / 1,120 | 2.9 / 2,968 |
| apps: a name | 2.7 / 168 | 19.6 / 1,763 | 4.1 / 1,257 | 2.5 / 1,763 |
| apps: how sign-ins to them went | 22.9 / 7,117 | 69.6 / 51,304 | 61.1 / 44,625 | 28.6 / 51,031 |
| app served to 2,000: first page | 3.5 / 168 | 3.9 / 4,033 | 5.9 / 4,033 | 4.4 / 2,033 |
| access: first page | 4.4 / 470 | 36.0 / 74,088 | 44.5 / 456,447 | 70.7 / 123,986 |
| access: of an app | 3.3 / 226 | 2.0 / 309 | 4.1 / 309 | 1.9 / 621 |
| invitations: first page | 3.9 / 212 | 11.6 / 7,995 | 16.5 / 10,935 | 13.4 / 42,855 |
| access requests: first page | 4.6 / 132 | 6.4 / 2,255 | 5.8 / 603 | 15.0 / 17,365 |
| what waits for a yes | 4.3 / 262 | 3.2 / 201 | 4.0 / 201 | 3.0 / 2,651 |
| agents: first page | 13.6 / 22,967 | 24.8 / 15,551 | 13.8 / 15,551 | 10.5 / 7,307 |
| keys: first page | 7.0 / 8,162 | 12.3 / 4,153 | 7.7 / 4,301 | 6.3 / 1,175 |
| log: first page | 11.3 / 104 | 14.0 / 108 | 44.9 / 108 | 12.5 / 108 |
| log: of a kind | 8.0 / 102 | 3.5 / 102 | 8.7 / 102 | 4.9 / 102 |
| log: of a kind that there is none of | 2.2 / 0 | 2.5 / 0 | 9.7 / 0 | 3.6 / 0 |
| log: about a person | 10.1 / 0 | 3.9 / 0 | 14.7 / 0 | 4.5 / 0 |
| log: about an app | 3.9 / 106 | 4.5 / 104 | 6.3 / 104 | 5.9 / 104 |
| log: about a group and a person | 8.2 / 4 | 6.4 / 4 | 5.3 / 4 | 4.7 / 4 |
| log: about an app by a person | 10.2 / 177 | 6.1 / 183 | 7.5 / 183 | 6.7 / 183 |
| log: about an app of a kind that there is none of | 8.9 / 4 | 7.8 / 4 | 7.1 / 4 | 5.0 / 4 |
| log: by a reference | 4.6 / 2 | 4.1 / 2 | 11.4 / 2 | 3.6 / 2 |
| log: 200 days ago | 3.3 / 102 | 3.1 / 102 | 26.1 / 102 | 7.9 / 102 |
| why somebody did not get in | 21.2 / 1,864 | 29.6 / 9,646 | 96.3 / 9,011 | 28.3 / 14,805 |
| rules: whom a second step touches | 14.8 / 897 | 399.5 / 433,631 | 516.5 / 433,631 | 411.9 / 433,631 |
| the whole organization, for a file | 45.3 / 11,470 | 227.9 / 361,603 | 541.4 / 369,749 | 408.6 / 375,289 |
| what goes with somebody who leaves | 53.8 / 3,027 | 98.3 / 85,781 | 955.1 / 1,173,932 | 140.0 / 204,012 |
| somebody leaves | 72.0 / 4,220 | 166.1 / 91,290 | 1296.1 / 1,179,344 | 266.9 / 209,527 |
| an app is taken from everybody | nothing to do it to | 546.3 / 274,100 | 775.5 / 274,100 | 620.8 / 274,100 |
| an app is given to a group | nothing to do it to | 19.7 / 17,722 | 25.0 / 7,399 | 20.8 / 17,722 |
| a group is removed | nothing to do it to | 16.5 / 18,308 | 34.3 / 18,308 | 20.1 / 18,308 |
| work that waits | 8.2 / 109 | 6.8 / 112 | 20.0 / 112 | 13.2 / 112 |
| sweep: what is over, first | 91.8 / 382 | 16974.8 / 52,493 | 67810.7 / 907,659 | 18215.0 / 53,212 |
| sweep: what is over, again | 69.8 / 382 | 150.2 / 50,565 | 541.6 / 904,628 | 204.6 / 51,055 |
| sweep: the log, first | 10.9 / 1,470 | 286.8 / 448,500 | 1295.0 / 448,500 | 323.0 / 448,500 |
| sweep: the log, again | 9.4 / 1,470 | 194.6 / 448,500 | 493.9 / 448,500 | 251.8 / 448,500 |
| sweep: the log read further | 3.6 / 0 | 5.6 / 0 | 5.2 / 0 | 9.7 / 0 |
| sweep: salts | 5.1 / 0 | 3.3 / 0 | 3.8 / 0 | 3.6 / 0 |

## Memory

What the image holds (2026-12-28), with an organization of 40,000 people, 400 groups and 640 apps, asked by agents with keys, on Linux with 28 processors (arm64). The most that it held at any moment, in MB, with the program's own files. At rest it is 38. Each was measured once, with a connection for each that asked. "Without" is without the image's `GLIBC_TUNABLES`.

| | One | Ten at once | Ten, without |
|---|---|---|---|
| Export (8 MB) | 81 | 90 | 172 |
| Plan of a file of 75 bytes | 79 | 111 | 232 |
| Plan of 1 MiB that changes nothing | 90 | 114 | 195 |
| Plan of 1 MiB: a new group of everybody and a new app for it | 156 | 232 | 364 |

Ten at once are not ten times one. One file of an organization is worked on at a time, so of the ten large plans one or two were answered and the rest told to come again, and two or three were not taken in at all, since one address may have 8 MB on the way. Of different organizations two are read or planned at once, and four applied.

**With passwords beside it.** Each password that is checked needs 19 MB, four at once. All of these asked again as soon as they were answered, for 15 to 25 seconds, two to six times:

| People in the organization | Sign-ins with a password, exports, lists, plans at once (as many connections) | The most, in MB | Without |
|---|---|---|---|
| none asked for | 50, 0, 0, 0 | 113 | 192 |
| 40,000 | 100, 10, 0, 0 | 171 | 528 |
| 40,000 | 50, 5, 5, 2 | 264 | 788 |
| 40,000, limit 512 MB | 200, 8, 10, 2 | 182 | ended in the second round |
| 1,566, limit 256 MB | 50, 2, 5, 2 | 128 | 261 |
| 1,566, limit 256 MB | 200, 4, 10, 2 | 142 | ended in the second round |

Measured a second time, by somebody else and with a plan that names 33,000 people going on beside the rest, 40,000 people took 306, also at the limit of 512 MB. So allow for some 300, not for the 264 and 182 above.

Not in it: connections that are open and ask nothing, and more of them than these.

**It comes to rest.** 500 exports one after another held 93 at most and 61 at the end, 500 plans of the small file 97 and 62; from the first 50 on the most did not grow. Without the settings it was 249 and 250, and about as much stayed taken.

**All three settings are needed.** One heap for all threads (`arena_max`) keeps what many exports leave from being kept for each thread. Alone it made passwords worse: the C library puts large blocks into the heap once one was freed, small ones come to lie between them, and the next 19 MB fit nowhere. 50 sign-ins at once then held 388 MB, and with 1,566 people the program was ended at 256 MB in each of three tries. `mmap_threshold` keeps those blocks out of the heap, so they go back at once. But then each password gets its memory anew, in 4,900 pages of 4 KB, which takes some 3 ms more of a processor, and 7 to 27 % fewer signed in each second. `hugetlb` asks for pages of 2 MB, and that is gone. It needs `madvise` or `always` in `/sys/kernel/mm/transparent_hugepage/enabled`, which is how Linux comes; with `never` passwords take those 3 ms longer. Two heaps in place of one were no quicker, and held 185 where one held 171.

**What it does to signing in.** Two copies at the same moment on the same database, one with the settings and one without, each with 4 processors and 50 at once. Sign-ins with a password in a second, five rounds and four for those alone:

| | Without | With |
|---|---|---|
| Alone | 191, 173, 112, 86 | 183, 172, 110, 95 |
| Beside 10 that ask for lists | 169, 75, 111, 126, 152 | 163, 77, 123, 119, 154 |
| Beside 5 exports of 40,000 people and 5 lists | 64, 107, 106, 105, 143 | 58, 92, 89, 100, 124 |

So they are as quick alone and beside lists, and 5 to 16 % fewer while somebody exports 40,000 people again and again without a pause. The exports themselves are then 14 to 35 % fewer: all threads wait for the one heap. The 95th percentile of 20,000 questions of the front check was 323 and 200 ms without and 314 and 194 with, and of 2,000 sign-ins with a passkey 875 and 866 (one round; in the second the trial itself went wrong).

The machine was busy with other work (a load of 27 to 61 on 28 processors), which is why the two ran side by side: what is to be compared is each pair and not the numbers. Not measured: the same on x86-64, whose C library is the same version and knows the three settings, and on a machine with `always` or `never`.
