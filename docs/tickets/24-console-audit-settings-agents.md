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
