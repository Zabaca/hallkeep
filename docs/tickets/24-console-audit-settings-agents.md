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

## Result of 24a

The log and the settings.

- **Settings** (`console/src/settings`): five lines, each with how it is now, and a title that says how many are not the usual. Sign-in rules, how long a sign-in counts, the mail server with its test letter, how long the log is kept, and the name. Before Save, what the change does to people: for the ways to sign in, what gets worse with how many people it is, the gravest first. A rule that would shut out whoever saves it is refused at its field. The mail password is typed, sent once, and never kept in the browser.
- **The log** (`console/src/audit`): a title that says what is shown, one field that finds a name, an app or a kind of entry, the rest behind Filter, what is looked for as words that can be taken away, all of it in the address. The time of a line opens its entry beside the list, under a title that says what happened. The download follows what is shown.

Measured on a laptop with 300,000 entries: a page of the log is answered in under 50 ms for every filter tried but one, and drawn in under a second. The one is an app or a group together with a kind that it never has: 0.8 s, since everything about it is read. The whole log downloads as 113 MB in 9 s.

Changed outside these folders:

- The words of the refused sign-in rules, in `crates/api/src/organization.rs`: a way to sign in is called what people call it, and "save again" stands where "send this again" did.
- A link in the More menu or the account menu loaded the whole console again. `App.tsx` now gives React Aria a router (`goTo` in `lib/address-bar.ts`).
- Groups stands under More once that menu has more than one place, so the walk in `console.spec.ts` goes there through it.
- The API client keeps `Hallkeep-Warning`, and the browser tests can start Hallkeep with more in its environment.

The counts come from `POST /rules/touches` of ticket "for-the-console-3", which the program does not have yet: the tests make its answers up, and until it is there the page says what a change does without numbers, and that nobody could count. It is spoken by `worse`, how many stand lower than now, and says how many joined too lately to be counted. Nothing counts who is signed in, so what a change does to them is said without a number.

Left out, since the API does not say it yet, with places for it in the pages: which settings a file sets, one entry by its id, and letters that failed lately. The log holds no address that somebody came from, so an entry shows none. There is no setting for how long an invitation lasts. What needs approval comes with 24b.
