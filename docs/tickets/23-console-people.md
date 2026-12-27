# 23. Console: people, groups, and someone leaving

**Outcome:** a colleague is added in one form, and one who leaves is out in one action whose result can be believed.

**Read:** `docs/design.md`, the people screens of design C, `console/README.md`, results of 12, 13, 14 and 21, and ticket 22 with its Result (`22-console-apps`): what its page does with states, folding and words is the example.

**Owns:** `console/src/people`, `console/src/groups`.

## Build

- **Add someone:** address, groups, send. The link is always there too, for when mail is not set up. Several addresses at once can be pasted.
- **A person:** what they can open and through what, their groups, their role, how they sign in as far as an organization may know it (not which other organizations they belong to, and not that there are any), what they did lately. Start a recovery: says that it goes to their own address and that nobody here sees it.
- **Leaving:** what will end is listed before the button, and after it the report: what ended, what the app will notice within five minutes, what is left to do by hand and where. Ticket 34 adds provisioning to the same report. Coming back is by invitation.
- **Groups:** members, what they open, where they come from. Removing one says first who loses what.
- **What this moment needs, and the rest folded** (22): somebody invited who has not come yet, somebody who is here, somebody who left, are three different pages. The invited one leads with the link or the letter and until when it works; the one who is here with what they can open; the one who left with what is still to do by hand.
- **The link by hand** (17): where no mail server is set up, or an agent invited somebody, a button makes a new link for a person to hand on, shows it once (`SecretOnce`) and says that the one before stops working. An agent is never handed it.
- **An address** is said to be theirs or not yet shown to be, and what that means: some apps let nobody in without. Changing it says what happens until the new one is theirs: no letter goes out by itself, and they confirm it on their own page about how they sign in.
- **A recovery** (12): who may start one, that a second person may have to agree, that it is under way and until when, and how to stop it. Nobody starts one for themselves here, and the page says what they do instead.
- **Two with the same name** are told apart wherever a name stands alone: by their address.
- **A mail server** (13): "Add someone" says when letters cannot be sent and leads to the settings (24 makes that page; until then the command).
- Lists stay quick with 5,000 people: search and paging by the server.

## Done when

Browser tests for each path, at 360 px too. Someone made to leave loses an app that is open in another browser at its next refresh. The owner who is the last one cannot leave, and is told what to do.

## Result

**Built**

- *People:* the invited who have not come stand above, with an open mark; the title says how many there are, or how many were found; who is here stands in the order of the server, by name, and can be searched by name or address, the server paging 50 at a time; a search passes over capitals and marks, also among the invited; who is open beside stays in the list, also after leaving ("Left today").
- *Adding:* one form for as many addresses as are pasted, with or without names, and groups. Name, role and "I will pass the link on myself" are under Advanced. Names are read as a mail program or a spreadsheet gives them. A long list is sent whole and says how far it is. It ends in "a letter is on its way" with a button for a link instead, or in a link that is shown once. What went through many times over is one line; what did not is a list with the reason beside each, and can be tried again with the same names, groups and role.
- *Invited, here and left* are three pages. The invited one: letter or link, until when, a new link, send again, end it. Who is here: what they can open and through what, groups, signing in, a recovery, the log, and at the end, leaving. Advanced has name, address, role and the outside id.
- *Leaving* (also found by typing "Jonas is leaving"): one line says how much ends, what is left for you, the question. Whoever leaves themselves is spoken to, and what is left is "left for somebody else".
- *The report and the question before it* show what Hallkeep writes of somebody who leaves (ticket `leaving`), and read nothing from the log: "Lena Ortiz is out", when and by whom; what could not be read; one row for each app they signed in to, with what to do and how it was told; the apps they never used folded into one line; keys that stop, invitations they sent, files that still name them; until when the report can be opened. It says who is back and since when, and names files by what they are: in effect, only planned, or unknown.
- *A report that could not be written down* exists only in the answer to the end itself. The page shows that answer, says that it is the only copy and gives a button to copy it; the tab keeps it, over a load of the page too, until the tab is closed. Whoever left themselves stays on the page with it until they go on.
- *Who may not read the audit log* is told that the report takes that right, on the page of the person who left.

- *A recovery under way* stands on the person: since when, by whom, until when its link works, and "Stop it". Nothing says whether a letter went out, whether the link was used, or whether somebody else is awaited: the API does not tell. A person\x27s page says to everybody alike that some apps let nobody in whose address was never shown to be theirs, and where that is done.

- *Groups:* members with their address, what it opens, who is invited into it, the file that manages it, names and outside id under Advanced. Removing one names who loses what.

**Checked:** `scripts/check` clean on a Mac, and a browser test for each path in `console-people.spec.ts` and `console-groups.spec.ts`, the walk from adding to the report at both widths.

**Measured** in the real program: someone among 5,000 is found 0.3 s after the last key, a pause of 0.2 s included. The kit with React is 142.7 KB of 150, the first load 135 KB of 200. What a wide browser was told at the next refresh after somebody left: 400.

**Left out, because the API does not say it.** The pages have the places for all but the last three.

- Whether an address is known to be theirs. Under Advanced it says what follows from it.
- A recovery whose letter had to wait: the person shows it for an hour from the start and no longer, so after that the page has no "Stop it", though stopping still works through the API. The page says that the link works for an hour from when the letter goes.
- How someone signs in, beyond what the log says of the last app they opened.
- A list of the sessions of a person.
- Accounts inside apps, until provisioning (34). The report says that Hallkeep cannot see them.
- A report that could not be written, in another tab or browser: there is none to read. The page says so and points to the audit log.

A changed address sends no letter. The spec said that one does; it is corrected above.

**Decided here**

- The report says "They can no longer sign in with Hallkeep to anything at" the organization. Beside "Remove their account there" it says why: an app with a password of its own may still let them in. Hallkeep cannot know.
- Whoever leaves themselves is spoken to: "What ends when you leave".
- Nobody is offered to end a membership that the server would refuse, by the line or by the address of the page.
- An app stands open in the report when they signed in to it, there is a sign-in to end, or the word about their account is one the page does not know. When Hallkeep could not read what they signed in to, all of them do.
- Full names are used in buttons: a first name is a guess.

**Touched outside this ticket's folders:** `Field` takes `multiline`; a `SecretOnce` keeps line breaks, for several links; `Line` takes `said` and `SavingForm` takes `cancel`, both as 22 wrote them; `tests/browser/console.ts` has 22's `held()`; `tests/browser/app.ts` can ask for a refresh token and use it.

**Weak**

- Chromium only, and no screen reader was tried.
- Beside an open thing Home shows its title and jobs and not its list of what happened, which is how ticket 21 built it.
- What the program says when it could not read something, or could not tell an app, is hard to bring about in a browser: those tests take the program's answer and change it (`tests/browser/console-people-departure.ts`). The walk, the files and a report that could not be written are the program's own.
- Somebody who left themselves and looks at the window again is told that they are no longer signed in. "Look at this page first" keeps the only copy on the screen; signing in does not bring it back.
