# 36. Moving in from authentik

**Outcome:** a company's people, groups and apps come across, and nobody gets into something they could not open before.

**Read:** `docs/research/console-and-pages.md` section 6; ADR 0002; ticket 12 on hashes from elsewhere.

**Owns:** `crates/hallkeep`'s `import` command, its modules in `store`, `docs/moving`.

## Build

- `hallkeep import authentik` reads its API with a token (never its export files), and its database only when password hashes are wanted. It makes a **plan** (16) that is looked at and applied like any other.
- **Comes across:** people with their addresses, groups and who is in them, apps with redirect addresses, ids and secrets, access.
- **Does not, and is listed one by one with what to do:** flows, policies written as code, sources, outposts. An app whose access depended on such a policy arrives with access for nobody.
- **An app with no bindings there is open to everyone:** it arrives as a grant to a group made for it, and is marked for a look.
- **The id an app knows a person by is kept,** so that nobody gets a second account in the app.
- An address there is not a verified address here unless the operator says that it was. Two people with one address stop the plan.
- Passwords are carried as they are, with the moment at which each was set there, and replaced at the next sign-in. The moment is for people to read, and nothing is judged by it. A move that replaces a password somebody has here goes through `set_password` and raises their number (`people.means_version`, ticket 12) in the same change: only so does a sign-in with the one before end, and none that is under way gets in. Passkeys only when the hostname stays the same, which it says beforehand.
- The plan says what the first morning is like: each such password is checked once more slowly than one of ours, so in a rush some who are right are told no at first and get in at the next try. It names the numbers (ticket 12, Left), says to let people sign in over a day or two, and that passkeys do not wait.
- Running it again brings what is new and changes nothing made here.

## Done when

A real authentik in a container with 200 people, nested groups, 12 apps and the awkward cases above is imported; a test asks both servers who can open what for every pair and lists each difference as one that was announced. An app that worked there signs the same person in to the same account.

## 36a, ahead of 31: reading it

**Outcome:** a crate reads an authentik over its API with a token and gives what is there in our words, with a list of what cannot be carried and why. Nothing is written into Hallkeep yet.

- A real authentik in a container (`scripts/test-authentik`, pinned), filled by its own API with 200 people, nested groups, 12 apps and the awkward cases: an app without bindings, one with a policy written as code, two people with one address, somebody disabled, an app with a proxy, one with SAML.
- What comes out can be shown as the files of 16, whose plan is looked at like any other.
- Who can open what is asked of authentik itself for every pair and kept beside it, so that 36 can hold Hallkeep's answer against it.
- Its database is not read here. The token is in no error, log or `Debug`.

**The shape of 36a, approved 2026-12-27 (PR 113).** authentik agrees with our table on all 2,400 pairs of 200 people and 12 apps. What it showed, and what holds from it:

- A token that may see one binding gets a list of one and no word about the rest, so every other app would look open to all. Such a token is refused, with the rights it needs.
- Our answer is never more than what authentik lets through, and authentik's own `check_access` is more than that: it says yes for somebody disabled, and for an app whose flow turns everybody away.
- An app open to a group or to a policy in code comes out for nobody; the group is named as one that surely could.
- A sign-in flow that can turn people away closes the apps behind it. It is named once, and whoever imports can say yes to that one flow by name; there is no general way to pass over it. An agent's yes waits for a person.
- Access goes to the groups below, and nobody is put into the groups above. The report says it.
- What cannot be read for certain comes out for nobody, with its cause.
