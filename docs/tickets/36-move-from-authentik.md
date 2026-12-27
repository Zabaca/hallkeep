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

### Result of 36a

Built 2026-12-27: `crates/authentik`, with nothing that calls it yet, and `scripts/test-authentik`.

| | |
|---|---|
| `Authentik::read(yes)` | Everything there as a `Moving`: people, groups, apps, the flows that close apps (`gates`), and what is left, each with its reason and what to do (`left`). `yes` are the flows somebody said yes to, by name. A name that closes nothing is an error |
| `Authentik::says(moving)` | What authentik says for each person and app. It takes a superuser's token, since anybody else is answered about themselves without a word |
| `Moving::against(said)` | Each difference. `GetsIn` must never be there, `Announced` is in the report |
| `Moving::stopped_by()` | What somebody has to settle in authentik first: two people with one address, and groups that would have one name |
| `Moving::file(organization, said)` | The file of ticket 16, the secrets it names apart from it, and the apps that no file can set. **None** when somebody would get in whom authentik turns away, when groups would have one name, or when it is longer than a plan reads (1 MiB); each says what to do |

**Decided here**

- *Disabled people do not come.* Only an operator can disable somebody here, for all organizations at once, and a member who is not disabled gets in. They are named in the report.
- *Only a superuser's token is taken,* though the approved shape spoke of the rights that a token needs. No list of rights says that it sees all: 2026.8 gives all apps to a superuser alone, and in 2026.11 an installation can narrow any list by code (`rbac_custom_permissions`), for everybody but superusers. The refusal says how to make one that ends tomorrow.
- *A setting closes apps that are given to nobody* (`core_default_app_access` false, in both releases). It is read, and they are for nobody then. A setting of this kind that is missing or new stops the reading. The source of both releases has no other that says who gets in.
- *An app that nobody can sign in to there is for nobody,* though `check_access` says yes for it: OpenID Connect without `authorization_code`, `implicit` or `hybrid` among its `grant_types`, or without a redirect address; a proxy that no outpost serves; an app without a flow, or where no flow signs anybody in. `device_code` alone brings people in there and nobody here, so it is for nobody too, and the report says why.
- *Where no brand names the sign-in flow* authentik takes the first by its short name. That is so without brands, with one that names none, and for an address that no brand is for when none is the default. Every flow that signs people in counts then. authentik passes over one whose own policy says no and takes the next, so this can close more than it has to; a yes to the flow by its name opens it.
- *What closes an app is read twice,* since something that went and something that came between two pages leave the number as it was.
- *A group that is called by a short name keeps it,* since apps are told that name and can make `admins` their admins. The report names every group whose name changes, with both names and whoever has the nearest. When several would have one name and none is called exactly that, nobody can say which an app means: there is no file until somebody gives them other names in authentik.
- *Releases:* 2026.11, and 2026.8 from 2026.8.7 on. Every other is refused by name.
- *Groups:* access for a group is given to each group below it too. What differs from authentik is an app that is given to the upper group later: it does not reach those below, and the report says so at each of them.
- *Access that ends by itself* is for nobody. Over the API it takes their paid licence, so the test makes one inside authentik.
- *What is new is not understood:* a field that this version does not know, at an app, a binding, a flow or a stage, closes what it belongs to.
- *It has an end:* 16 MiB for an answer, 256 MiB for all, 50,000 of a kind, 500,000 pairs, 30 s for an answer and 30 minutes for the whole, and a number of steps for working it out. No answer is repeated in an error. A question that meets a 502, 503 or 504 is asked again, five times at most: under load authentik says 503 for a moment whenever it changes a worker (3 times in 20,000). One that got no answer at all is asked once more.
- *Apps that are open to everybody share one group* in the file, which with a group for each would be longer than a plan reads.

**What review found.** The setting, the rights, the brands and the short names above: the first version let people in by each of the first three. Then the grants of an app, which authentik's own answer on who can open it leaves out: since then `scripts/test-authentik` also signs everybody in and sends them to its sign-in page for each app.

**What a real one taught.** A binding of a flow is listed by another of its two ids than one of an app. The first version looked for one, and an app whose flow turned everybody away was open; only the real authentik showed it. Now either counts, and a flow that says it has policies while none is found is an error.

**What the rest of 36 has to do**

- Keep each app's client id and the id it knows a person by (`App::known_by`, `Person::known_as`). A file can set neither, and without them people get a second account.
- Make the people members first, since a file gives access only to members. Whoever shares an address is not in the file.
- Take the secrets from `File::secrets`. They are empty unless the token may change OAuth2 providers, and that is named.
- SAML apps, links and apps connected by something else are in no file.
- An agent's yes to a flow waits for a person, like any widening of access: `Gate::let_past` and `App::let_past` say which there were.
- Password hashes and the database: the next piece. Nothing of them goes into a log or a report.

Not read: requests for access that wait there, passkeys, and who is signed in. Named in the report when they are on, and nothing more: an app's encryption, a signature with its secret, one issuer for all apps, tokens of other issuers, basic auth behind a proxy, SAML's signatures and encryption, a sign-out that is told in the browser, a second step that everybody has to have. That changes in authentik's own flows are not compared, and that whoever runs authentik runs nothing here, is said once.
