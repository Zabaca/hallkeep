# 26b: what the second fresh look found

The first looker reached five goals of six, connecting an app half, and 12 of 13 points were mended (PR 84). The second, somebody new with the same goals and none of the first one's notes, reached all six, with 1, 1, 1, 0, 0 and 2 wrong turns. What they found, and who mends it:

## Sign-in pages (`26b-pages`, hk-b12)

| # | Found | To be |
|---|---|---|
| 3 | "How you sign in" says "Signed in with your password on ..." to somebody who signed in with a passkey and had only just set a password | What they signed in with, and when. Find out why it changes: if setting a password writes a proof into the session, look what else goes by that proof |
| 6 | The second step on a phone: "Point the app's camera at this picture", on the same phone; else 32 characters to type. "A passkey needs none", and none is offered | A link that opens the app on that phone, a button that copies the key, and the way to a passkey where the page speaks of one |
| 4 | Somebody whose membership has ended is told nowhere that it has. They ask for access and wait | The page that turns them away goes on saying the same to all (R33). "My apps" says of oneself that one belongs to no organization here any more, if that tells nobody else anything |
| 12 | The console has local times, these pages and the letters UTC | On pages the reader's own time where script runs, UTC without; letters stay UTC and say so |
| 14 | Whoever comes from the console to "How you sign in" loses the way back | A link to the console for whoever may open it |
| 15 | One refused visit stands twice in the log | Find out why; one visit, one entry |
| 1 | The log takes one `about`, so "Lena" and "Metrics" together cannot find who gave Lena access to Metrics | `about` twice, both have to be so: API, command, description. For the console's box |

## Console (`26b-console`, hk-b22)

| # | Found | To be |
|---|---|---|
| 2 | Adding an app, "I am not sure", then "Choose Yes or No first." | "I am not sure" goes on: the app is added without a connection, and its page says how to find out and what to ask whoever runs it |
| 1 | "Lena Metrics" in the log's box offers only what Lena did | Once `about` can be given twice: "about Lena Ortiz and Metrics" first, "by Lena Ortiz, about Metrics" after it. "Filter" with one thing on offer takes it |
| 10 | The line at the top says "or say what you want done", and to "who let Lena into Metrics" it says that nothing is called that | Where words name a person or an app, it offers the log with them |
| 7 | An app that works and one that does not both say "... is added. Now connect it." until somebody signs in | That sentence only right after adding; later: that nobody has signed in through it yet, and what to do in each case |
| 8 | After a mend: "it would stop at something else", with no button; whether it works for Ana can only be tried by giving oneself access | The next mend has its button there too. That it is only shown at the first sign-in is said where one looks for the check |
| 9 | Neither the invitation's form nor its page says what a group opens | Under each group the apps it opens, in the form. The same mends point 13 of the first look |
| 11 | "owner gave ...": an agent called owner reads like a person | An agent is called an agent in the log's sentences |
| 13 | "Two things happened today" stands above two things to do | The heading says what is below it |
| 15 | "Left today" with a green dot | Not the colour of somebody who is there |

## Asking for access (`26b-answer`, hk-b18, after `who-asks`)

5: the page promises "The answer will be here and with your apps". After a no it is; after a yes nothing says so, and no letter comes. So: a yes is told in both places, with the way into the app, until it was opened or for 7 days; and each answer goes out as one letter to whoever asked. Whoever gets no answer because nobody could say yes is still told nothing (R33), and the letter's time tells nothing that the page does not.

With it, found by reading: `app_opened` says in the log which asked-for things an app was not told. Of an address that an admin changed this answers whether it is one of the person's (R38 asked by another way). Of a changed address the log says the same in both cases; whether the app itself is told is looked at along with it.

## Borne

- "Opens at its own address": the demo's apps have no address to open. Real ones get it when they are added.
- "SSO", "OpenID", "callback URL": they are what the other app calls it, so that its settings are found.

## Result: sign-in pages

- **3.** Setting a password, like adding a passkey, writes a proof into the session on purpose: whoever set it knows it. How fresh a sign-in is, how long the session lasts, which organizations let it in and what apps are told go by that proof. It lets nobody do more than before: it takes a sign-in of the last 15 minutes, with which the same person could add a passkey, and it stands for no second step. So the proof stays, and only the sentence is mended. The proofs cannot say it: a new password removes the old one's, and a second passkey takes the place of the first one's. So a session keeps what opened it and when (migration 0038), and the page says that. Of a session that an earlier version began it says only when.
- **1.** `about` can be given twice, in the API and the command. The rarer of the two is read, however many entries name the other. The list of access can be read for groups alone (`given_to=group`), and says of each app whether it is turned on, for the invitation's form.
- **4.** "My apps" says "You belong to no organization here any more" and what to do, to whoever signed in here themselves. Not to whoever came through an outside login alone, whose owner would learn it. The page that turns people away is as it was.
- **12.** A small script at the head of the page puts the reader's own time in while the page is read, before it is drawn. A test looks at every frame, with the script made slow: none has UTC in it and nothing moves. Without script, and in letters, it is UTC and says so.
- **6.** On a device that is touched there is a button that opens the authenticator app with the key in it. The key can be copied, and where a passkey is taken the page leads to one. Tried in Chromium as a phone, not on a real one with a real app.
- **14.** "Go to the console" is on "How you sign in" for the same people who have it on "My apps".
- **15.** The page that turns somebody away wrote an entry each time it was loaded, so also when somebody came back from asking for access. Now a visit has one number, made from the request, and the request keeps what was last written of it (migration 0038), changed together with the entry. So the same is not written twice in a row, by several copies either. Another reason is another entry with the same number, and so is the first one when it comes back, or when the page saw the app open in between. Access that was given and taken again while nobody loaded the page is not seen, so then nothing more is written than the log has of the access itself.

## `written-addresses`: what an admin can learn from an address that they write

Found on 2026-12-27 and tried: an admin who changes a member's address reads from an app of their own whether that person has shown the new one anywhere else. `Tx::profile` reads the address anew at every call, so one opening of the app is enough, and then one address after another can be tried through userinfo or a refresh, without the person doing anything. ADR 0002 says "one each time that the person opens it", which is wrong until this is in. (hk-b18, migration 0042, after `26b-answer`.)

- An app is told an address that was changed only after the person said here, after the change, that it is theirs. Until then none, whichever way it asks: ID token, userinfo, refresh, front check, SAML, provisioning.
- They are asked on the way into an app that asks for the address, and on "My apps": one press when they have shown it already, a code when not, and "Not now" goes on without it. Nobody can say it for them.
- It is noted on the membership and falls with the next change. Whoever joined with the address or proved it here is not asked.
- An admin sees the same words whether or not it is shown elsewhere.
- All other ways were looked for from every read of `person_emails`, and most of them tried. Closed by the same rule: the front check's headers, the letter to admins through an organization's own mail server, the answer's letter, and the entries `address_given_up`, `address_vouched` and `address_taken_back`, which an organization reads only of an address that it shows and that the person said here is theirs. Recovery that an admin starts takes the address by the same choice as when the person starts it. Not a way: the count when sign-in rules are weighed (480 pairs, none differ), approvals, the log of sign-ins. Left: whoever is invited again with another address accepts on a page that names it.

Built on 2026-12-27 (hk-b18), refusal R43:

- `memberships.address_said` holds the word. Another address takes it away; a new name, or the same address in other letters, does not. A trigger lets only a scope that names the organization and the person set it, so it is false for whatever an import or provisioning makes. Who was given another address before the migration is asked once.
- The word is for one organization. A code that is asked for on "How you sign in", which names each organization that shows the address, is a word to each of those, and not to one that wrote the address after the page was drawn.
- Everybody whose address is not said is asked, with mail or without. At first nobody was where there was nothing to press, and hk-r12-1 found that this gave it away: without mail only those were asked who had shown the address, so an app in a frame that nobody sees read it from who came straight back. Where no mail is sent the page now says whom to ask, and "Go on without it" is the way on.
- "Not now" holds for one session and one app, and for whatever takes the place of that session. It is kept on the session, by a form that no other site can send, and nothing of the address is in it, so a new address does not end it either. "My apps" goes on saying it.
- Saying that an address is theirs and changing one's own address waited for each other (34 deadlocks in 150 writes against 250 presses). Both take the person first now.
- Whoever came through an outside login is not asked until they sign in with something of their own, and `whoami` told such a session whether the address is shown. It does not any more.
- A word of the operator that an organization may not read stands in the operator's log alone.
- Found on the way: the connection test said of every app that asks for the address that it gets none, since it did not name the organization. And a mail login with a character that nobody sees was shown without it to whoever had to say yes to it, and kept with it: it is refused now.
