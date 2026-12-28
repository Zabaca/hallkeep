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

One night a week `scripts/large check` compares the rows with `scripts/large.rows`.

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

What the image holds (2026-12-28), with an organization of 38,352 people, 400 groups and 640 apps, asked by agents with keys, on Linux with 28 processors. The most that it held at any moment, in MB, with the program's own files. At rest it is 35. Each was measured once.

| | One | Ten at once | Ten, without `MALLOC_ARENA_MAX=1` |
|---|---|---|---|
| Export (8 MB) | not by itself | 92 | 172 |
| Plan of a file of 75 bytes | 81 | 117 | 236 |
| Plan of 1 MiB that changes nothing | not by itself | 115 | 246 |
| Plan of 1 MiB: a new group of everybody and a new app for it | 155 to 174 | 238, one or two answered and the rest told to come again | 382 |
| A file of 1 MiB made to be hard to read (tables in tables), refused | 562 | 570 | not measured |

Ten at once are not ten times one, since one file of an organization is worked on at a time. Of different organizations two are read or planned at once, and four applied. So two of the last kind can come together, from two organizations.

**It comes to rest.** 500 exports one after another held 92 at most and 76 at the end, 500 plans of the small file 88 and 62; from the first 50 on the most did not grow. Without the setting 249 and 250, and about as much stayed taken. With `MALLOC_ARENA_MAX=2` it was 144 and 132.

**Signing in gets no slower by it.** Two copies at the same moment on the same database, one with the setting and one without, each with 4 processors and 50 at once: 20,000 questions of the front check that let somebody through, and 2,000 sign-ins with a passkey from the page to the session, three times each. The 95th percentile in ms:

| | Without | With |
|---|---|---|
| Front check | 177, 159, 200 | 175, 162, 202 |
| Sign-in with a passkey | 400, 551, 1795 | 424, 544, 1803 |

The machine was busy with other work (a load of 27 to 46 on 28 processors), which is why the two ran side by side: what is to be compared is each pair and not the times. In the slow third round 39 of the 2,000 sign-ins without the setting and 18 with it were told to wait, as whoever tries too often is.

**While somebody exports 38,000 people again and again without a pause, it does.** Then all threads wait for the one heap: in five such pairs the front check took 6 to 15 % longer at the 95th percentile, and signing in between 18 % less and 67 % longer. Two heaps were hardly better, so it is one.
