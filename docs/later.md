# Later

The one list of what reviews and builders found and nobody has mended. Nothing here lets the wrong person in, crosses organizations, leaks a secret or loses data: that is mended before a piece goes in. Stage 6 works through it.

- The lead adds a line when a finding does not block, in the commit that takes the piece in, and deletes it when it is mended.
- What is decided and stays as it is stands in [the honest list](tickets/60-hand-over.md), not here. What a ticket has still to build stands in the ticket.

| What | What it costs whoever meets it | Found in |
|---|---|---|
| **Slow or stuck** | | |
| Keys that a copy has not seen since its start are looked up in one question for all of them | An organization whose look-up always took too long would shut out every such key. No question that slow is known | PR 54 |
| By one old count, reading the rules of a person's organizations reads all memberships once for each of them | In 500 organizations each step takes 4 to 9 s, in 1,000 of them (200,000 people) nobody gets in. The way to mend it is tried: memberships first with `OFFSET 0`, then `organizations` by `CROSS JOIN LATERAL`, 27 ms (`belongs_to` in `access.rs`) | PR 67 |
| By some old counts, deciding for somebody in very many organizations reads the memberships of each | 1.4 s with 500 organizations, 5 s with 1,000 | PR 67 |
| A whole group is taken away in one statement: 5,000 people with 40 apps take 3.4 of the 4 s | Larger ones are refused, and whoever meets it takes the people out first, in parts, as the answer says | PR 61 |
| By some old counts the list of 5,000 people passes 15 s, and that of 50,000 grants takes 4 to 7 s | The page fails until Postgres has counted anew | PR 63 |
| 1,000,000 entries that Postgres never counted take 52 s to read after an update | Until then the report on somebody who leaves says since when the log is known | PR 52 |
| Under full load an update can run out of its minute, since sign-ins take `people` and `sessions` in both orders | It changes nothing and is started again; once in about 30 starts, 138 s. One order in all sign-ins would end it | PR 52 |
| A long read, a dump, a `VACUUM` or a `CREATE INDEX CONCURRENTLY` on any table stops an update after a minute | The old version goes on until that is over. For the index the message says that the database went away, which is not what happened | PR 52 |
| An update that writes a table anew shows "no access" for a moment to some who sign in during it. 0025 does | They are sent on by themselves, but for an app that asks quietly (`prompt=none`). Nobody gets in by it. Only an installation from before 0025 meets it; a test should keep later migrations from it | PR 52, 56 |
| **Words and small gaps** | | |
| The weekly check of the large database compares the rows that were read, not the answers. A call that is suddenly turned away reads less and stays green | A fault there is seen later. One more column in `scripts/large.rows` with the answer that is expected | PR 119 |
| The answer to an agent names whoever applied the file, also when a part was undone and somebody else did it again by hand. An agent that plans the same file again before the answer ends its own request without "done" | Reads wrong; nothing is done or left undone by it | PR 41 |
| `is_allowed` is there twice in the store's `approvals.rs`, and `Gravest` has no word for a new SAML key that signs | Nothing yet. The word is due with 32e | PR 41 |
| `what_members_have` in the database is called by a test only | Nothing. The next migration in `store` drops it, with the comparison | PR 121 |
| An account that is handed to somebody else inside the app, with only its password or its display name changed, still carries the address of whoever had it | Provisioning takes it for theirs, since nothing in it says otherwise | 33 |
| A move from authentik with thousands of people and several apps open to "everybody but" some gets no file, since it would pass the 1 MiB that a plan reads | Those apps have to be given to a group in authentik first. The refusal says so | 36a |
| Apps with SAML, LDAP and proxies were not opened through authentik's own pages in the comparison with it, only OpenID Connect | A difference there would be found by whoever moves | 36a |
| `kım` and `kim` count as two people's names at an app with SAML, but are one in an app that compares in capitals | In all of Unicode the only such letter. An admin who gives both can meet it | PR 116 |
| An app with SAML that knows people by an attribute, not by the name, gets nothing from an id that was taken over from elsewhere | They are new there. The page of 32g should say it | PR 116 |
| "Going on to …" stays in the browser after an app with its own kind of address (`com.example.app:`) was opened, and its button, pressed late, says "This sign-in is over" | Reads wrong, and opening the app again helps. With a web app it is met only when that is slow | PR 118 |
| The command cannot start or stop somebody's recovery | It takes the console or the API | 12 |
| The settings of the mail server are not part of a configuration file | Two installations are kept alike by hand | 13 |
| A letter can outlast two days when Hallkeep was off for days, and stopping the recovery then writes no entry | The link ends all the same | PR 56 |
| A newer text of a file that was refused is not kept | The report on somebody who leaves does not say that it names them | PR 52 |
| "If you were changing something" is shown to whoever pressed Join or Sign out | They may not think of that as a change | PR 54 |
| In the console, a refused change of the rules stays at its field while the counts below are about what is typed now | Somebody reads two things about two changes | 24a |
| An hour after a recovery began the console shows none, though a letter that had to wait may still go | No "Stop it" there; the API stops it | 23 |
| The rules page offers codes by mail without a word where the installation has no mail server | Nobody gets a code; the page should say so | 24a |
| A number of days that was typed can turn into hours when somebody else changes the unit meanwhile | The page shows it before Save | 24a |
| Two words in the log: "Tried again today at 23:32" is about a time to come; a day in the address that cannot be read is shown, and the list holds everything | Reads wrong, hides nothing | 24a |
| An address typed into a sign-in page stays in that browser's cookie for 15 minutes, also after signing in or out | At a shared computer the next person can learn whose it was; taking the cookie away at both ends most of it | 25 |
| An app that outlasts signing out is in no list once the sign-in it was opened from has ended | Whoever lost a device cannot see or end it from their own page; an admin can | 25 |
| Whoever ends their own membership, belongs to another organization too, and got a report that could not be written, loses its only copy when the window is looked at again | Three rare things at once; their groups, access and apps are still in the log | 23 |
| A link that downloads by the server's answer, pressed in the moment in which a part of the console is lost to an update, counts as leaving | Grey bars for ten seconds, then a message with a button; no such link in the console now | PR 69 |
| Listening over days tells whether an address is known: a letter for somebody costs a TLS handshake with the mail server, one for nobody none (61.5 of 100 with STARTTLS, 49.6 without TLS; some 50 tries, 2 to 7 days, and 250 to 800 letters to the person) | Two ways to mend it: the same connection and login for nobody, then the end without a letter, after a look at what that lets a stranger do to the mail server; or letters on a thread that they do not share with the answers | letters-alike |
| Whoever has a letter of their own turned away together with one to somebody else can see from its second try whether that address is known | One look is enough during a flood, with a mail server that turns first tries away (4 of 4 against 0 of 4); nothing showed without a flood. A letter for nobody that makes the same connection would end this and the line above | letters-2 |
| Each letter makes a connection of its own | Sending several over one would save a TLS handshake and a login each, and 421s. But a connection that is there because somebody was written to makes the next letter quicker, which tells. It would take connections that are opened by the clock, whether there is a letter for somebody or not | letters-2 |
| Hallkeep ends sign-ins at an app one by one, so an app can miss one | A logout token with `sub` and no `sid` when a membership ends would close all at once, for apps that support it; an idea, not tried | PR 71 |
| Nobody can mark a missed end at an app as dealt with by hand | The report says "NOT told" for as long as the log is kept | PR 71 |
| Two admins name the same mail server for the first time: the second reads "This is not the name of a mail server" under a right name | Saving again works | 24b |
| Somebody else signs in from another tab, and the first page is not looked at again before Save: what stood there is saved as the newcomer's change | The log names the wrong person; what is saved is what was meant | 24b, older than it |
| The report on somebody who leaves does not list the requests of their agents that ended with them | They are over, and nobody can say yes to them; only the report is silent | 17, comes with `agents-list` |
| An app that was removed reads "An admin turned Payroll off" to whoever asks for it | Not so, and nobody acts on it | `who-asks` |
| An old `hallkeep` command against a newer server prints "A key for the agent , with the role ." for a key that still waits for a yes | It ends as if it had worked, and no key is there | PR 36 |
| An app that ten people or fewer can open can be removed by an agent and made again under its name with another address, without a yes | It is a new app with a new client ID, so the old one does not open; it can mislead people | PR 36 |
| The report on somebody who leaves holds the program's clock against the database's: an app told within their difference after it was opened is said not to be told | On the careful side, a sign-out by hand too many; one clock takes a migration | PR 80 |
| The console shows the reader's own time, letters and the sign-in pages say UTC | Eight hours apart to look at, though each says which it is | 26, first look |
| Whoever asked for an app gets no letter when the answer is yes | They see it when they look | 26, first look |
| The API's answers are not compressed | Only lists of 200 names would be felt: 66 KB, about 0.3 s on a slow phone | 26, for stage 6 |
| A copy of the program that stands still while it gives turns holds up the letters of all copies for 5 s | Rare, and it ends by itself | PR 62 |
| Behind one address (an office, a proxy that is not named) somebody who asks for 450 codes holds up their neighbours' for 18 s, after 500 the answer is 429 for them too | Others are not touched; name the proxy | PR 62 |
| A key made at the machine asks for the recovery of the only owner: it is told that it waits, and nobody may say yes | It is over after a day; `hallkeep recover-owner` is the way out, and the answer should say so at once | PR 36 |
| When an admin says yes to a request for access, the page says that a second step is asked for here, not whether this person has one | The API tells no admin what somebody has set up; it would be told in the answer to the yes | 26, PR 84 |
| Two words in the log's box, a person and an app, find what that person did at the app, not what others did to their access to it | The log takes one `about`; looking for the person alone finds both | 26, PR 84 |
| A group's page does not say which apps the group opens (point 13 of the first fresh look) | The page does not read them; each app's page says it | 26, PR 84 |
| Rare Japanese forms of a letter and Mongolian lose the mark that chooses the form; a name pasted with marks around it is refused, with a message | Such a name is drawn plain; keeping those marks needs a list of where they do something | who-asks, PR 83 |
| Correcting only somebody's name makes their address read "Nothing here shows that this address is theirs" until they leave and come back | It errs to the careful side. It takes a column for when the address last changed, with the next migration that touches memberships | who-asks, PR 83 |
| Access tokens last five minutes, which the Bitwarden apps take for nearly over: with Vaultwarden they renew before about every request | It works and is noisy; a length for each app would mend it | 35, PR 81 |
| Of the ten apps that were tried nobody tried signing out from either side, phone apps, or access that is taken away from somebody who is signed in | Before the hand-over with Grafana and GitLab at least | 35, PR 81 |
| What stands below something that still loads cannot be seen yet, and can have the keyboard's focus for that moment | To show it would let it jump by up to 560 px at 360 px width when the rest arrives | 26b, PR 93 |
| What moves on a console page only after a press or a change of a filter was not looked at | The pages were watched as they load, once each | 26b, PR 93 |
| The letter about who waits for access goes to an admin only if they have shown the address that stands there. Whoever runs the organization's own mail server can try addresses of another admin, one a letter, and see which one they have shown (83, by reading) | Low: it takes the mail server and an admin's rights | Send it whenever the address is as they joined, and never otherwise |
| A mail server's login with a mark in it that nobody sees is shown without the mark and kept with it (83) | Low: signing in to the mail server fails and the page does not show why | Refuse the mark where the login is typed |
| The list under the find line was not tried on a real phone with its keyboard up, nor with a screen reader by ear, nor Escape on its "try again" button (102) | It rests on how React Aria places and closes a list | In the trial, with a phone |
| Several copies of the program share what the mail server takes, and each counts only its own connections: a letter is turned away now and then, and only one to somebody can bring that about (2 of 25 against 0 of 25, two copies and a server that takes three) | It needs a mail server that takes fewer than all copies together use. Dividing the setting by the number of copies avoids it. The way to end it is in the last section of [ticket 10b](tickets/10b-limits-on-tries.md) | fewer-connections |
| **Before the first real mail server, and on main now:** with a mail server that takes few connections, how late one's own letters come tells whether an address is known | `HALLKEEP_LETTERS_AT_ONCE` set to what the mail server takes closes it (measured: no letter late, no difference). `letters-by-hand` takes out the number that sets itself, which told more | fewer-connections |
| The page that asks for a code carries the ids of all organizations that show the address in its own address, 37 bytes each | By that sum somebody in some 200 organizations passes 8 KB, which some proxies refuse. Not tried | PR 120 |
| Who ended an agent is looked up in a way that reads the whole organization by its shape (`select_approvals!`, a `coalesce`) | Only for requests whose agent, key or person has ended. Not measured | 17b |
| With `HALLKEEP_LETTERS_AT_ONCE=2` and a mail server that takes 3 to 4 s a letter, a second try can wait about two minutes in a flood | Slow, and nothing is lost | PR 92 |
| "Only these apps" on the pages of agents offers the first page of apps, with no way to the rest | Whoever has more than 200 apps narrows a key by the command line | PR 103 |
| Beside an agent's key for some apps, one whose maker is only a helper by now can still start a recovery, and "What it may do" does not say so; the line of that key does | A recovery waits for a person where approval is on | PR 103 |
| Whoever is signed in and signs in again in the same browser with a password keeps the old line under "How you sign in" ("Signed in with a passkey on ...") | The password is added to the session that is there. With a passkey the line is new | PR 95 |
| Turning off the address in the ID token does not reach an app that somebody is signed in to until that sign-in ends | It is said at the setting. The same holds for groups | PR 104 |
| The first page and the page to sign in take longer than in step with the number of somebody's organizations: 1,000 in 91 ms, 5,000 in 786 ms, and of 50 loads at once by such a person 40 are told to come back | Only for somebody in thousands. `judge_inside_each` copies the whole session for each organization, which is probably why (not measured apart) | PR 106 |
| A name with a Greek capital Nu or Upsilon in place of N or Y is not taken for the same name | Two letters more in the table of `plain-addresses` | PR 41 |
| Migration 0039 holds the table of people while it fills a column: 4 to 5 s in which nobody gets in, with 100,000 people | Nobody has that many before 0039. The next such column goes in three steps: the column and its trigger, the fill without a lock on readers, then `NOT NULL` | 17b |
| **Tests** | | |
| The test that a request and its answer are read by one clock catches its mutant in only 2 of 20 runs | Hold the clock, or drop the test and say so | PR 83, hk-r12-1 |
| `whoever_comes_back_begins_with_nothing...` finds two clocks put back in only 2 of 20 runs, since both often fall in the same microsecond (83) | Low: a failure would only hide an address that was shown | Have the test set the two times apart by hand |
| The browser test "turning off, removing and a new secret" was red once in a full local run, and green 16 times of 16 alone | Cause not found; read the trace if CI shows it | PR 84 |
| No test notices when `forget_departures` finds its rows with `IN` again | It would be slow by an old count | PR 52 |
| The source test for `IN` does not see one behind a table's short name (`m.person_id IN (`, in `people.rs`) | A slow statement could come in unnoticed | PR 70 |
| `console.spec.ts:558` and `a_code_that_cannot_be_sent...` failed once each on a busy machine, cause unknown | A red run that says nothing | 12 |
| Not judged by mutants: what 12 changed since bf4b03e | A line there may have no test | 12 |
| The container job compiles the image a second time, most likely in the test's own `compose build` | Five minutes more for each pull request; not on the longest path | PR 64 |
| One sign-in that somebody holds stops the rest of upkeep for that round, since its token fails first and then the sign-in itself | What is over stays an hour longer and is not good by it | PR 70 |
| `connections_that_hang_are_let_go_of` failed once at a load of 50, cause unknown | A red run that says nothing | PR 67 |
| Where a press replaces what was pressed (an invitation, a removal, a saved secret) the focus goes to what came of it, also while somebody types | Keys pressed at that moment are lost. Nothing is shown in a wrong field | PR 133 |
| Two agents ask for the same plan, and the first one's yes applies it: a yes to the second says that the plan is outdated, though nothing is left. `plan_applied` in `plans.rs` drops what was wanted when a yes applies it; hk-r16-1's mend is with hk-b17 | One plan made for nothing. The safe side | PR 136 |
| `leaves_nothing` takes every `TooMuch` for "time over", also too many steps or too much to keep | A file that grew past those says "try again" at each yes until its time runs out | PR 136 |
| No test notices when the letter to an admin about a request says that an address is known though the person has not said it here (`asking.rs:564`) | A change there could tell it by letter | PR 136 |
| R43's test asks every tool and every GET route, but not the routes that write, nor new filters, though its comment says all. By hand none of 107 answers told anything; the mend is in hk-b17's next small piece | A new route that writes could tell whether an address is known, and only older tests might notice | PR 136 |
| Unconfirmed: whoever left and comes back as the same person through an older copy during an update probably keeps their former first and last name beside the new name | An app shows an old name until somebody sets it | PR 123 |
| No test notices when the store's own check goes, that whoever applies a file and may not change an owner changes no owner's names (`change_person`, `invitations.rs`). The plan has the same check, and that one is tested | A change there could go unseen | PR 123 |
| The program's tests hardly ever have somebody who is only in B with an app of A: refresh, own page, own sessions, signing out. hk-r13-1's walk lies in `hallkeep-wt/lists/r135-walk-paste.py` | A wrong wall is noticed by the store's tests alone | PR 135 |
| With wrong counts (3 rows on 500 pages) `app_sessions_open_since` is read from end to end when a code is given or taken, 983,000 rows, 0.2 s | Slow until Postgres counts again | PR 135 |
| The field for the reason of a no says "The agent reads this", and not that all who can look here do and that the log keeps it; a reason typed with a no that fails otherwise is lost | Somebody writes more than they would have | PR 138 |
| One debug test, `each_risky_change_waits_for_a_person`, needs 1.8 of a test thread's 2 MB; a release of the program needs a tenth. Whoever sees it overflow boxes the next thing | A red run that looks like a crash | PR 138 |
| In an app's settings a long help text squeezes the label beside it to one letter a line at 1440 px (the tick for the ID token) | The label cannot be read | PR 123 |
