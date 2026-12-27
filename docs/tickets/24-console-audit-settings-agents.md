# 24. Console: what happened, settings, agents and their questions

**Outcome:** a person decides what an agent asks in ten seconds, knowing what it means, and can find out later who did what.

**Read:** `docs/design.md`; results of 14, 16, 17 and 21.

**Owns:** `console/src/audit`, `console/src/settings`, `console/src/agents`.

Built in two parts: **24a**, the log and the settings, on the branch of 23; **24b**, agents, approvals and plans, when 17 and 17b are on main. 22 and 23 with their Results are the example of how such a page shows what the moment needs.

## Build

- **What waits for a yes:** which agent, on whose word, what it would change and for whom, as corrections. Yes and no with a fresh sign-in; the given answer is written on the request. What agents and other people wrote is shown as their words, never as ours.
- **A plan** (16) is read the same way, with who gains and who loses, and removing needs its own tick.
- **Agents:** each with its keys, role, limits, end and last use. Making one ends with what to paste into the agent: the address, the key once, and where the docs are. When the answer with the key was lost, the form offers another one (`another` in `useAdding`), and that must end the lost key too: a new key does not take the old one's place, so two working keys would be left. Test it.
- **Audit log:** ruled lines, sentences, filters that are in the address and can be sent to someone, export.
- **Settings:** how people sign in, how long a session lasts, mail with a test, the organization's name, what needs approval. Each says what a change does to people now ("4 people have no second step and will be asked for one"). What a file manages says so and names the file.

- **What earlier pieces left for these pages.** 12: rules for passwords, codes and the second step, and what a change asks of whom. 13: the mail server (its password sealed, a test letter, what the last letters met) and how long invitations last. 14: how long the log is kept; how many people a change of the rules would shut out is not told by the API yet: say what you need. 16: what a file sets is named beside it, and changing it here says that the file changes it back. 17: turning approval off, agents, and who allowed a change, in the log. 17b: programs let in by a person, for 30 days.
- **An entry of the log** opens beside it: who, by which key or program, what was before and after, the address that it came from where the log has it, and "Why?" for a sign-in that was stopped (18, 22).

## Done when

Browser tests: an agent asks to make an admin, a person says yes, and the log names both. A rule that would shut out the one changing it is refused on the page with the reason. Text with markup, direction marks and 5,000 letters in every field an agent can write leaves the page whole.

## What the API gives for it

Built 2026-12-26 (`for-the-console-3`), for the log and the settings.

- **Whom a change of the rules touches:** `POST /rules/touches` with what `PATCH /rules` would be sent. Counts by the rules as they are and as they would be, and how many stand worse then than now. It is refused as the change would be. A route of its own and not a parameter of the change: another answer, and an agent's look beforehand waits for no approval.
- **It never says who.** What somebody has set up is theirs, so each member is asked in their own scope, inside the database, and no wall is opened for it (migration 0023). In an organization of two, a count still tells the one what the other has, and so does asking before and after somebody's membership is ended.
- **Whoever joined or came back in the last seven days is counted as `joined_lately` and nothing else.** The first version counted them like all. Somebody new has the one thing that they joined with, so whoever asked before and after saw by a second one that this person was here already, and belongs to another organization, which ADR 0002 forbids. In seven days anybody can have set up more.
- **The refusal `rules_shut_out_owners` keeps the same seven days,** in `PATCH /rules` as here: it told of a new owner whether they had more than they joined with. An owner who joined or came back lately does not count there, but for whoever is signed in and asks themselves, and for the first owner while the organization itself is as new, or it could not change its rules. The price: rules that only a new owner meets are refused for a week, and an older organization whose owners are all new cannot change its ways to sign in by a key or an admin that long. An owner who is signed in can. A change that leaves the ways to sign in as they are asks about no owner.
- **In an organization's own first seven days the refusal can still tell, and that is borne:** the first owner gives the role up for a moment, so that a newcomer is the first, and has it back from a second mailbox of their own. Only the operator makes organizations, and it is over after a week. The mend, by whoever joined first of all, owner or not, would keep a key from the rules when that person has stepped aside.
- **`last_owner` tells the same of a new owner, and that is borne:** whoever learns it gives up the role for it, and the mend would keep a sole owner who leaves in place for a week.
- **How many are signed in is not told.** With few people, and asked again and again, it showed in which hour a colleague signed in, also for another organization. The page says it without a number: whoever signed in longer ago than the new time has to sign in again.
- **`no_way` counts who could not help themselves.** Whoever has a password alone and is asked for a second step can set one up only with a code by mail beside it. So without a mail server they are in `no_way`, and with one in `second_step`. Two are not seen from here: whoever set their password in the last 15 minutes gets further than it says, and so does whoever may still type a password because another organization of the installation takes one.
- **Speed:** 5,000 people in 0.34 to 0.49 s in the program over HTTP, on tables that Postgres had counted while they were empty, on a busy Mac with a debug build. A statement has 5 s.
- **`set_by_file`** on the organization and on its rules, as on apps and groups.
- **One entry of the log:** `GET /audit-log/{entry}`. The log has no network address of whoever did something, and none was added: `Event` says what is told of each kind, and that is a decision by itself.
- **Letters that failed:** `GET /mail/failed-letters`, those of all invitations whatever became of them. A recovery or a code by mail is not among them: that it failed would tell an admin what somebody did to sign in, and which address they have.

## Result of 24a

The log and the settings.

- **Settings** (`console/src/settings`): five lines, each with how it is now, and a title that says how many are not the usual. Sign-in rules, how long a sign-in counts, the mail server with its test letter, how long the log is kept, and the name. Before Save, what the change does to people: for the ways to sign in, what gets worse with how many people it is, the gravest first, counted by `POST /rules/touches`, and how many who joined in the last seven days are not counted. What Save would be refused with is said before it is pressed. A line that a configuration file sets says which, and so does its panel. Letters of invitations that failed are listed with why and what becomes of them. The mail password is typed, sent once, and never kept in the browser.
- **The log** (`console/src/audit`): a title that says what is shown, one field that finds a name, an app or a kind of entry, the rest behind Filter, what is looked for as words that can be taken away, all of it in the address. The time of a line opens its entry, read by its id, beside the list, under a title that says what happened. The download follows what is shown.

Measured on a laptop with 300,000 entries: a page of the log is answered in under 50 ms for every filter tried but one, and drawn in under a second. The one is an app or a group together with a kind that it never has: 0.8 s, since everything about it is read. The whole log downloads as 113 MB in 9 s.

Changed outside these folders:

- The words of the refused sign-in rules, in `crates/api/src/organization.rs`: a way to sign in is called what people call it. The refusal about owners says what main says, "Then send this again." with it.
- A link in the More menu or the account menu loaded the whole console again. `App.tsx` now gives React Aria a router (`goTo` in `lib/address-bar.ts`).
- Groups stands under More once that menu has more than one place, so the walk in `console.spec.ts` goes there through it.
- The API client keeps `Hallkeep-Warning`, and the browser tests can start Hallkeep with more in its environment.

Nothing counts who is signed in, so what a change does to them is said without a number. The made-up counts in one browser test are for the orders that are hard to bring about; the walk asks the program.

Not there, since the API does not say it: the network address that somebody did something from, and how long an invitation lasts. Which file sets something is said for the sign-in rules and for the organization, not for the mail server. A refusal stays at its field until Save is pressed again or the change is put back, as with every form of the console. What needs approval comes with 24b.

## 24b, how it looks (agreed before building)

- **Home** has one list of what waits, people's requests for access and agents' requests alike. An agent's leads to the approval page by "Read and answer"; the console never says yes itself. In the accent only what the reader may answer. A list that could not be read says so.
- **Agents**, first look: what each did, what it may do now, last used, when its key ends. "Add an agent" asks a name and what it may do ("Only reads" preselected) and ends with the key once, the server's address and a line to paste. Behind Advanced: only these apps, how long, each key. "End this agent" shows first which keys end.
- **What an agent wrote itself** stands apart from what Hallkeep says.
- **Settings:** whether risky changes by agents wait for a person. Turning it off is behind Advanced, turning it on is not.
- **Every form** keeps what was typed when a change asks for a fresh sign-in; a pull request of its own, first.
- **Left out:** a page for plans. There is no list of them, and the approval page shows all that a file does.

## Result of 24b, first part: signing in again

A change that takes a fresh sign-in is refused with `sign_in_again`, and the refusal has the button that leads there and back. What was filled in is there afterwards in the forms that change something.

- Most forms kept a draft already. The mail server form did not: it keeps all but the password, says so at the field, and sends nothing until the password is typed again. A password goes only to the server and the login that it was typed beside: another host or login chosen by hand empties it, and so does anything that somebody else changed meanwhile.
- The test address, a role chosen on a person's page and the part of a long list of invitations that did not go are kept too.
- What is folded away is open when something in it was filled in, or it would seem to be gone.
- At the mail server form an emptied port is the usual one, and two admins both keep what they changed or are shown both.

Each of these forms has since been tried against the program's own `sign_in_again`, and one more was found to lose what was typed: the address that is pasted to give an app back its way in. It is kept now.

Not kept: what is typed to search, and a tick that confirms a loss, which is given again.

## Result of 24b: what waits, and the switch

- **Home** has one list of what waits. An agent's request gives its name in quotes, the first sentence of the API as it is, how much more its page says, on whose word it asks and until when it can be answered. "Read and answer" leads to the page of the request. What the reader's role may not answer comes after, without the accent, says who answers it and is not counted in the title. Whoever may only read the organization sees agents' requests and not people's.
- **Settings** has a sixth line, "Risky changes by agents", marked when they are not waited for. Turning that off is behind Advanced and says what an agent then does without a person. What already waited stays listed and can still be answered.
- The console cannot tell from the API that a request is to start the reader's own recovery, which they may not answer. It stands in the accent for them too, and its page refuses.

## Result of 24b: agents

- **The list** has every agent by name, with what it may do now, when it was last used and when its key ends. One that does nothing at the moment says so. The server finds by name and gives 50 at a time; ended ones are shown on asking.
- **One agent:** what it did comes first (the last five entries of the log, and the way to all of them), then what all its keys can do together, whether what is risky waits, and why it does nothing when it does, with what to do. Its keys are behind Advanced, each with the apps it is for and the button that ends it.
- **An app's title stands in no sentence of Hallkeep's.** Whoever runs an app can give it any title, an agent too, so apps stand one to a line, each as a handle.
- **A new key starts as the one it stands for,** also when that one no longer works: its apps, whether it only reads, how long it was made to work. The form says which key that is before anything is pressed. Where the apps of that key are gone, "Only reads" is chosen; every app only by somebody's choice.
- **Add an agent** asks a name and what it may do, "Only reads" preselected. It ends with the key once, one line to paste where the agent runs (`export HALLKEEP_SERVER=... HALLKEEP_KEY=...`, tried as pasted), the server's address and the description of the API. Behind Advanced: only these apps, and for how long.
- **A lost answer with the key:** "Make a new key" ends the lost key before it makes another, so no two work, also when that answer is lost too.
- **A name that an agent has** is refused. The API would have given that agent another key, which is not what "Add" says.
- **End this agent** lists the keys that stop, those of other agents that were made with them too, and how many requests are dropped, when any wait.
- **End this key** says that keys which the agent made for others go on, when there are some.
- Whoever may only read sees agents and changes nothing. An owner's agent is changed by an owner only.

What an agent wrote stands on these pages only as names of things, each as a handle. Its words about a request are on the request's page and on Home.

Changed outside `console/src/agents`: what stands beside a secret that is shown once (`kit/SecretOnce.tsx`, `save/`), what `Advanced` says when it holds no settings, a note in `Confirm`, and `save/kept.ts` for the look at the name.

The key that a new one starts as is read from the list of agents, found by name. When `GET /agents/{agent}` gives it, that is one read less.

No line for programs that speak MCP: 17b is not on main.
