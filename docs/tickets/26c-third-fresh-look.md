# 26c. What the third fresh look found

**The look (2026-12-27, main at b7a01ad):** somebody new, as the one who runs an office, let an assistant in, answered two of its requests, looked up who allowed what, changed a key that had leaked, and ended the assistant. All seven goals reached with three wrong turns; one half of one was not: a no has no place for its reason. The yes button that says exactly what it does, the request that stands first on the first page, and the plain refusal of the old key were better than expected.

**Outcome:** whoever answers an agent knows what is asked, what it is now, and can say why not; whoever changes a key that leaked ends the old one without being told by anybody.

## `26c-console`, now (hk-b22). The console and the pages alone

| What they saw | What it becomes |
|---|---|
| After "Make a new key" nothing says that the old one still works, nor where to end it. Both read "Key made on 27 December"; the question before ending does not say which | When the new key is shown and saved, the next thing on the page is the old one: "The old key still works. When deploy has the new one, end the old one", with the button there. For a key that leaked, one way does both: a new key, and the others end at once. Two keys can be told apart: time as well as day, "the newest", "last used 3 minutes ago"; the question names it in the same words. More than one key that works is not under "Advanced" |
| How long the key works, and for which apps, stand under "Advanced", below the button | "Works until 26 January 2027" with a way to change it stands in the form, above the button. The apps stay under Advanced, and the line by the button says "for every app" |
| "Last used today at 09:21" beside an entry of 09:22 | What is stored may be some minutes old. Say it no more exactly than it is known |
| The search of the log: "admin" finds nothing, although entries say "the role admin", and the hint offers "a word for what happened" | A word that stands in an entry's sentence finds it, or the hint says which words do. It never says "Nothing here is called that" of something that is there |
| "Robin Vega refused what an agent asked for" | Which agent, and what. Look first at what 17b's log does |
| "allowed by you", for whoever asks on somebody's behalf | The name, and "(you)" beside it |
| The headline breaks the address: "ana.duarte@exam / ple.com" | An address breaks before the @ or not at all, and a long question is set smaller. R38 holds: name and address together |
| "On the word of Robin Vega", "No key that works now was ever used", "The one that does the most works until", three things to copy after an agent is added | Plainer words; the one thing that most people need first and large, the others behind "Other ways" |

## `26c-approvals`, after 17b (hk-b22, looked at by hk-r16-1)

| What they saw | What it becomes |
|---|---|
| **A no has no place for a reason**, before or after | A no can have one, up to 500 letters, never asked for. The agent hears it in the answer, by MCP and with `hallkeep approval show`, marked as the words of a person; the log has it. Migration 0041 |
| **"A password or a code sent by mail is enough", when only the password was allowed** (`crates/api/src/settings.rs`, seen by the lead in the picture) | It names only the ways that count after the change. The same sentence in the plan and in the log |
| A change of the sign-in rules does not say how it is now, nor what it means for the people here | Now and then side by side, and the count that Settings shows before saving; a link to the settings |
| "...has the address X, which nothing here shows to be theirs and belongs here since 27 December 2026." | Two sentences, and whether it is a warning: "Nobody has shown yet that this address is Ana's: an admin wrote it. She belongs here since 27 December 2026." |
| Asked for something that is there already: "The name: Something of this kind ... has this name already" | "There is a group called night-shift already", with its link |
| An invitation that an agent made waits for a yes, and whoever opens its link before that reads that it "does not work any more" (seen while the trial was rehearsed) | "This invitation is not ready yet. Somebody has to say yes to it first; try the same link later." It names nobody, and a link that is over or was never one is still answered alike |

**Not a finding:** the agent "owner" in the demo is the demo's own.

## Done when

Each row has a test or a journey that fails without it. The journey of the agent goes on to a no with its reason, and to a key that leaked. Then somebody new walks goals 3 and 6 once more.

## Result of `26c-console` (2026-12-27)

Every row of the first table but one. What was chosen where the ticket left it open:

- **The old key** is offered at the top of the agent for keys that the newest one was made in place of: made on the form since the console was loaded, or else made to do the same (role, only reading, apps). Two keys made to do different things may both be meant to stay, so they are listed in the open, each with its button, and nothing says to end one.
- **A leaked key** is a tick in the form of a new key. The button then says both. Where the old one cannot be ended, the new one is shown all the same, and the page says that the old one may still work.
- **A use** is noted at most every five minutes, so it is said as "in the last 10 minutes" or "around 09:21".
- **The search of the log** still looks for names and kinds: the API has no search of the lines, and one would read the whole log. A kind is now found by the words of its lines too, kinds that had no word can be looked for, ended agents are found, and what is said of no find no longer says that there is nothing.
- **An address in the headline** of a request is kept whole on each side of its @, and breaks inside only where no line could hold that side. A question of more than 60 letters is set smaller.

**Left for `26c-approvals`:** "Robin Vega refused what an agent asked for" names neither. The entry of an answer holds only the approval's id and the answer, also with 17b, and the request itself is removed a week later, so the agent and what it asked have to be written into the entry. The journey's no with its reason comes there too.

## Result of `26c-approvals` (2026-12-27)

Every row of the second table. What was chosen where the ticket left it open:

- **The reason of a no** is behind "Say why, if you say no", closed and never asked for, with the warning to put no secret in it. One that cannot be kept (over 500 letters, or with a mark that nobody sees) answers nothing and stays typed. The page of the answered request shows it too. It is in the entry of the answer as long as the log is kept, while the request goes after a week.
- **The entry of an answer** names the agent and what it asked, for a yes as for a no: "Robin Vega said no to the agent deploy, which asked to change how everyone signs in". An entry from before says what it said.
- **A change of the rules** is compared with the rules of the moment at which the page is read, not of when it was asked. Whoever may not change the rules is told nothing of whom it touches.
- **The link that waits** is known by the hash of its secret on the request (migration 0041). Only the holder of the link gets that answer, and it lasts as long as the request does.
- **Who has not said here that their address is theirs** is counted apart by every count of whom a change touches, the console's too. What they can sign in with goes by whether they have shown an address elsewhere, so a count of it told an admin who wrote an address whether it is theirs.
- **An address that did not come from the person** is said on the page to be one that "nothing here shows" to be theirs: they may have shown it elsewhere.
- **Also, from the review of typed-stays:** that somebody could not be let in to an app, or put in a group, stays told under the field, with their name, until it is put away or the same is tried again, also when their line goes with the next letter typed.

## The fourth look (2026-12-27, main at 1c42dbf)

Somebody new walked the agent's question once more, with an invitation that waits for a yes: all five goals reached, one wrong turn, in the search of the log. Now and then side by side, ending a leaked key at once, and the log in whole sentences with the reason were better than they had expected.

**Mended now, `asked-again` (hk-b22):** an agent that asks again for what was refused gets a new page that says nothing of the no, and hears "nothing is wrong with the request". It could ask until somebody tired says yes. The page and the agent are told of the no, when, and why.

The rest is in [later](../later.md). That the newcomer had no app is right: "Everyone at the practice" is a group that somebody made, and nobody put them into it.
