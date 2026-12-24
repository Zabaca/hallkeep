# 24. Console: what happened, settings, agents and their questions

**Outcome:** a person decides what an agent asks in ten seconds, knowing what it means, and can find out later who did what.

**Read:** `docs/design.md`; results of 14, 16, 17 and 21.

**Owns:** `console/src/audit`, `console/src/settings`, `console/src/agents`.

## Build

- **What waits for a yes:** which agent, on whose word, what it would change and for whom, as corrections. Yes and no with a fresh sign-in; the given answer is written on the request. What agents and other people wrote is shown as their words, never as ours.
- **A plan** (16) is read the same way, with who gains and who loses, and removing needs its own tick.
- **Agents:** each with its keys, role, limits, end and last use. Making one ends with what to paste into the agent: the address, the key once, and where the docs are. When the answer with the key was lost, the form offers another one (`another` in `useAdding`), and that must end the lost key too: a new key does not take the old one's place, so two working keys would be left. Test it.
- **Audit log:** ruled lines, sentences, filters that are in the address and can be sent to someone, export.
- **Settings:** how people sign in, how long a session lasts, mail with a test, the organization's name, what needs approval. Each says what a change does to people now ("4 people have no second step and will be asked for one"). What a file manages says so and names the file.

## Done when

Browser tests: an agent asks to make an admin, a person says yes, and the log names both. A rule that would shut out the one changing it is refused on the page with the reason. Text with markup, direction marks and 5,000 letters in every field an agent can write leaves the page whole.
