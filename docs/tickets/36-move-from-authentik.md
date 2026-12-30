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
| `Moving::files(organization, said)` | The files of ticket 16 since 36b: the groups, then one for each app, and the apps that no file can set. **None** when somebody would get in whom authentik turns away, when groups would have one name, or when one of them is longer than a plan reads (1 MiB); each says what to do |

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

- Keep the id by which each app knows a person (`App::known_by`, `Person::known_as`). A file cannot set it, and without it people get a second account.
- Make the people members first, since a file gives access only to members. Whoever shares an address is not in the file.
- SAML apps, links and apps connected by something else are in no file.
- An agent's yes to a flow waits for a person, like any widening of access: `Gate::let_past` and `App::let_past` say which there were.
- Password hashes and the database: the next piece. Nothing of them goes into a log or a report.

Not read: requests for access that wait there, passkeys, and who is signed in. Named in the report when they are on, and nothing more: an app's encryption, a signature with its secret, one issuer for all apps, tokens of other issuers, basic auth behind a proxy, SAML's signatures and encryption, a sign-out that is told in the browser, a second step that everybody has to have. That changes in authentik's own flows are not compared, and that whoever runs authentik runs nothing here, is said once.

## The shape of the rest

Written 2026-12-27 on top of 36a, before any code, and approved the same day with what stands under "Decided on it". Read for it: our own code, the source of authentik 2026.11.1 and 2026.8.7, and of Vaultwarden 1.38.0. Nothing of it was run.

**What "nobody notices" can be.** Whoever signs in there with a password, alone or with the digits of an app, does the same here. Two things are new to all: they type their address, since Hallkeep has no user names, and press once that it is theirs (R43). Whoever has a passkey there gets a letter and makes a new one. The guide has the sentences to send to people beforehand.

### Step by step

Hallkeep stands beside authentik under a host name of its own that stays. **Until the last app has moved, people and groups are looked after in authentik, and an app's access where the app is.** Whoever leaves meanwhile is ended in both, by hand and at once.

| | What they run | What they read | What they decide |
|---|---|---|---|
| 1. Look | `hallkeep import authentik look`, with a superuser's token that ends tomorrow. It writes the files of step 3, which hold no secret | What comes, what does not, and what to do about each. How many will need a letter | What has to be mended in authentik first. Whom an app is for that comes for nobody |
| 2. People | `... people`, at Hallkeep's own machine. It changes nothing and prints a link | One page: how many people, passwords and letters, whose addresses, which flows are let past | **An owner says yes there:** to these people, to these addresses being theirs, to each flow by name. Then the same command does it, if it still reads the same |
| 3. Groups, apps | `hallkeep plan` and `apply`: a file for the groups, one for each app | The plan | Whether each app is for the right people. After this **the token is ended**, which the command and the guide say |
| 4. One app | `... check grafana` with a new token, `hallkeep try grafana`, then the new address in the app's own settings | Who can open it on each side, and as whom the app knows them | **When** |
| 5. The end | `... check`: no app is left | What stays behind | **Turning authentik off.** Until then each step can be taken back |

`check` also says who was disabled there and still gets in here, who is new and whose groups differ, with the command for each. It runs before each app. An agent can do everything but the yes in step 2, which is a page of approvals (17) for whoever runs the command. That is no wall against whoever runs the machine, and an agent with an admin's key can give access to a new app without a yes today. It makes sure that a person has read it.

### Decided on it

- **The one yes counts for exactly one state.** The page says in numbers and names what it opens: who gets in to what, whose addresses are vouched for, and who comes with less than they had there. When authentik or a file has changed since, it is asked anew.
- **The letter with seven days is not for whoever gets a role inside Hallkeep.** An owner or an admin never comes by a letter alone: somebody who is there already vouches for them, or they sign in once with what they had.
- **`preferred_username`** goes out under four conditions: only to an app that was told it there, only of those who came with it, each once in the organization and never given to anybody else, also after they left, and nobody changes it here.

### Passwords

- **A password opens nothing here until the address counts** (`password_of`). So the operator's word on addresses, which is an extra in the spec above, is what hashes rest on. The report says before it whether people could change their own there.
- **Hashes are only in authentik's database,** in another table since 2026.11, and with a lock on some that has to be read. The guide has the statements for a login that reads those columns and nothing else, and for removing it.
- **What comes:** `pbkdf2_sha256`, which is what authentik makes, with 1,000,000 rounds in both releases (we take 1,500,000), and the moment at which it was set. A later run brings a newer one only over one that was brought and not used yet, through `set_password`.
- **What cannot come:** none there (outside logins, LDAP), a locked one, and `argon2`, `bcrypt_sha256`, `scrypt` and `pbkdf2_sha1` as authentik writes them.
- **None comes without the second step that stood beside it,** or a stolen one opens here what it did not open there. The digits of an app come along when they are of the usual kind (six, 30 seconds, 20 bytes). Beside a passkey, Duo, a text message or a code by mail, the password stays behind.
- **Whoever has no password here gets a letter:** a recovery that an admin starts, whose link should last seven days and not an hour for somebody who was never signed in here. It opens to whoever reads that mailbox, as an invitation does, which can be less than authentik asked of them. The page in step 2 says how many. Without a mail server they do not get in.
- **Our usual rules ask for a second step,** so whoever has none sets one up at the first sign-in. `look` counts them.
- **Whoever is a member here already** is found by the address, and nothing of theirs is brought.

### Passkeys: not in the first version

One belongs to a host name, so it could come only if Hallkeep took over authentik's: all apps in one night, with no way back for each. And it takes more than the row: it holds authentik's 64 letters for the person, where our sign-in looks for an id of 16 bytes (`sign_in.rs`).

### One app, over and back

1. `check` asks authentik as whom the app knows each person (`preview_user`, in both releases) and holds it against Hallkeep's answer. A difference is a second app account, and stops the step.
2. An admin of the app makes sure that they get in without any login server. Our templates say how.
3. The issuer's address, the client id and the secret are changed in the app. The old secret cannot come (36b).
4. One person signs in and finds their own things, and the app has as many app accounts as before.
5. **Back:** the three old values. Nothing was touched in authentik, so it works at once. What stays is what the app made meanwhile for people who are only here.

**The id is not enough for every app.** Vaultwarden keeps the issuer with it: after a move it refuses whoever signed in before ("Existing SSO user with same email") until its own table is changed. The other nine of `scripts/try-app` have to be tried before the guide names them.

**`preferred_username`** is sent by authentik and not by us (35b), since one that we make up could be somebody else's. An app that knows people by it would make everybody a second app account. So the name that they had there is sent, to that app alone and of those who came with it ("Decided on it").

### What it needs from 31

- **Who somebody was there:** a membership with their id in authentik, each once, for a later run. Groups have `external_id`, which 36b fills, and apps are found by their short name.
- **What an app calls somebody:** for an app and a membership the id, once in that app. And for a membership the name above, once in the organization, with which apps are told it. Neither is ever given to another, also after they left: `saml_person_ids` with the memory of 32d, and best one table with it. It is read wherever `subjects` is today: tokens, userinfo, front check, a told sign-out (SQL in 0009 and 0022), the explanation, the test sign-in.
- **A scope,** at the machine alone, that makes a person with membership, address, password and second step without their browser. An entry in the log for each, and a kind of approval that holds counts and a print of what was read, and never a hash.
- **No client id that is given.** No secret comes, so an app that moves gets new settings anyway, and its old id would save nobody anything (decided 2026-12-27, 36b).
- **Hashes need nothing:** `passwords` has room for them, and one from elsewhere is known by its form.

### In parts

Lines are without tests and are guesses.

| Part | What | Needs | Reviewers | Lines |
|---|---|---|---|---|
| **36b Looking** | `look` and `check`. A file for each app in place of one for all, so the 1 MiB holds for each by itself. Who has which second step. `preview_user`. `users/me` once more at the end of `read`. First half of `docs/moving` | **can begin now** | one | 900 |
| **36c Its database** | Hashes and second steps of both releases, read by that login. A layout that it does not know is refused. No hash in an error, a log or `Debug`. Nothing uses it yet | **can begin now,** beside 36b | two | 500 |
| **36d Bringing** | `people` with its page, the ids by which apps know people, a later run. Cut into four: "36d, before any code" | 31, 36b, 36c | two | 3,500 |
| **36e Over and back** | The ten apps of `scripts/try-app`, from a real authentik to Hallkeep and back, by the guide alone. "Done when". The guide finished | 36d | one, who has only the guide | 600 |

SAML apps come after 32e, by the ids that 32c keeps.

**Left out of the first version:** passkeys; signing in by user name; other second steps, and recovery codes; people disabled there; outside logins (44); an installation with several organizations, where an address can be somebody's already, so `people` says no; ending somebody here by itself; writing anything to authentik; a page in the console.

**Not known yet:** how the nine other apps take a new issuer, and whether each has a page to change all three values on.

### 36b, built

2026-12-27. `hallkeep import authentik look` and `check` (`crates/cli/src/import`), and the first half of [docs/moving](../moving/README.md).

| | |
|---|---|
| `look ADDRESS` | The report, in words or as JSON: what has to be settled there first, each app with how many can open it there and here, the flows, how people will sign in at best, and the rest with what to do. It needs no Hallkeep |
| `look --into FOLDER --organization NAME` | The files too: `groups.toml` and an `app-NAME.toml` each, into a new folder that only its owner can open. `--let-past FLOW` says yes to a flow |
| `check ADDRESS [APP...]` | Who can open an app here and not there, with why, and the other way round; who is no member yet, who is disabled there and still here, whose groups differ. Each with the command. `same` in the JSON is true only when nothing differs and everybody could be compared. Since 36e-1 it says whether to switch each app, and ends with 11 where that is no yes |

**Decided here**

- *No secret comes.* authentik sends it with the rest, and it is passed over and in no file. Hallkeep takes only secrets of its own making, at the plan and at the token endpoint, since one from elsewhere could be guessed. The shape above had said that an app's secret stays. So each app gets a new one, and three values are changed in its settings and not one. The way back is the three old ones, for as long as authentik runs. Since they are changed anyway, bringing the client id saves nothing, so it does not come either: each app gets a new one, and 31 and 36d need no "client id that is given".
- *`look` says where the three stand in an app* that has the name of one of our templates (`crates/cli/src/templates.rs`, which holds the files). Only by the whole name, since a wrong one sends people to settings that are not there: "Home" is not Home Assistant. One called "Git" is told that there is no template.
- *The token comes from `AUTHENTIK_TOKEN` alone,* never from a flag.
- *An app is found again by its short name, a group by its external id,* which the files set.
- *Groups take as many files as they need,* so the 1 MiB is only met by one group of some 40,000 people. A group that was made for one app is in that app's file.
- *Whoever is asked for has to be a superuser at the end as well as at the beginning,* for each of the four rounds of questions. Whoever is made less in between is shown less, twice alike, and is not told.
- *As whom an app knows somebody is asked of authentik itself* (`preview_user`), for each who can open it. That finds what its settings do not say: code that makes the id, or one id for two people. An app where authentik fails at that is named, and the rest goes on.
- *The digits of an app count before what else somebody has:* the two together were enough there.
- *`check` says each time that the ids do not come yet,* since whoever moves an app now gives everybody a second account in it.

**What review found.** `check` said "There is no difference" though somebody had no address there or shared one, there or here, and though a flow can turn people away that authentik's answer leaves out. Now they are named under "Not compared", and `same` is false. An address from authentik, which people can write themselves, stood bare in the commands to copy; now it is one word for a shell. The guide has more steps by now: a group's new name goes into the app's settings when it moves, an invited person is a member only once they used the link, and `check` and `plan` need a key.

**Not seen:** that somebody is disabled there who has no address there and is still a member here. `look` names everybody who is disabled.

**Measured** on a loaded machine, with 200 people and 14 apps: 1,194 questions of what an app is told took 14 to 20 s, and all of `look` 75 to 88 s, by a build that is not optimized.

**Tried:** both releases by `scripts/test-authentik`, with second steps, an app that is told by code, and a group whose people can change their address. `look` and `check` by hand against that authentik, and the files read by `hallkeep check`. From `look` to an applied plan and a `check` before and after somebody left: `crates/hallkeep/tests/command.rs`, against a small server that answers as authentik does.

**What a red run taught.** The run for 2026.11 was red once here and once in 36a at the same line: authentik said yes for an app that a setting had closed. Each of its processes keeps the settings in memory, and one that nobody asked for a while gives its first answers by what they were then, before it reads them anew (`authentik/root/cache.py`, and seen by hand). Hallkeep reads the setting itself from its database, so nobody gets in by it. After such a setting was changed there, a few answers of `look` and `check` can be old, and a second run has the new ones. An old no at an app that is open means no files, with the advice to read it again.

**Not tried:** the files of a real authentik applied to a Hallkeep, since its 200 people would have to be members first, and moving an app by the guide.

### 36c, before any code

Read for it in the source of both releases, not run.

**What the login may read.** Three tables in 2026.11, two in 2026.8, and of each only the columns that are needed:

| Release | Table | Columns |
|---|---|---|
| 2026.11 | `authentik_stages_password_passworddevice` | `user_id`, `password`, `password_change_date`, `locked_at` |
| 2026.8 | `authentik_core_user` | `password`, `password_change_date` |
| both | `authentik_core_user` | `id`, `uuid` |
| both | `authentik_stages_authenticator_totp_totpdevice` | `user_id`, `key`, `step`, `t0`, `digits`, `confirmed` |

- The guide has the statements that make it: these rights and no other, read-only by default, one connection at a time, with an end tomorrow. And the one that removes it.
- **A login that can do more is refused,** before anything is read, and the refusal names what it can: a superuser, one that may make roles or is in another role, one that may write anywhere, or read any other column of authentik's. So nobody gives authentik's own login because it is at hand. Postgres is asked what it may do, and nothing is tried. A right that everybody has (`PUBLIC`) is told as that, since it cannot be taken from this login alone.
- It goes over TLS, or to this machine, as the token does. The password of the login comes in a variable and never by a flag.
- A table or a column that is not as written above is a refusal, and nothing is guessed.

**What is done with a hash until somebody uses it.**

1. *While it is read:* one transaction that reads alone, into memory of ours that is wiped when it goes. What the driver holds is given back and not wiped: the rows as they arrived, and the text of an error, in which Postgres can quote a value. The type has no `Display`, no `Clone` and nothing that writes it as JSON, and its `Debug` says that there is one. In 36c nothing takes it further.
2. *Between the look and an owner's yes* it is kept nowhere. The yes is for people, forms and the moments at which passwords were set, and its print is made of those, not of the hash. After the yes it is read anew, and a moment that is another by then needs another yes.
3. *Once it is here* it lies in `passwords` as every other, and opens nothing until the address counts. The first right use puts one of our own making in its place. It goes with the person when they are ended. The key of the digits is sealed as soon as it is read, as those that are made here.
4. *One that nobody used within 90 days* is removed, and that person comes by a letter. 36d builds this. Decided 2026-12-27: the days can be set, nobody is written to unasked, and the console names who has not come from day 60 on.

**What a report, a log and an error may hold:** how many of each form, who comes with which, and who is locked there. Never a hash, a salt, a key of the digits, or anything worked out from one. Errors of the database are told by our own words, since its own can quote a value. A test reads a database with known ones and looks for each of them in all that comes out: the report, the JSON, every error, the log at its most talkative, and every `Debug`.

### 36c, built

2026-12-27. `crates/authentik/src/database.rs`: `Database::at(address, password)` and `read(&moving)`, which gives the hashes and the keys of digits of those who come. Nothing uses it yet. `docs/moving` has the statements that make the login in each release, and those that remove it; the tests run them as they stand there.

**Decided here**

- *What is read is of the same person.* A row says whose it is by a mere number, and every authentik has a person 5. With the address of another one, such as a trial, somebody would have got the password or the digits of whoever has their number there. authentik gives everybody a random id (`uuid`), its API names it and the database has it, in both releases. So it is compared first, for everybody: where it differs, or the person is gone, nothing of theirs is asked for and `changed` names them. Where it agrees for nobody, it is another authentik's database, and that is said.
- *A password is the one that authentik spoke of.* The API names the moment at which it was set, and the database has it beside the hash. Where the two differ, nothing of that person is taken, their digits neither, and `changed` names them too.
- *The database that authentik runs on, and never a copy or a backup.* An older copy has the same ids. It still has the password of somebody from whom it was taken since, because authentik keeps the moment when it makes one unusable, and the key of an app that was removed. Nothing in either says so, so Hallkeep cannot tell. The statements in `docs/moving` say it, and the guide of 36d says it where the address is asked for.
- *Only those who come are asked for.* No hash of somebody disabled, of a program or of anybody else is ever read.
- *What a login can do is asked of Postgres itself:* a superuser, one that may make logins, databases, schemas or tables, copy the server, pass over the rules for rows or has the rights of another login; every table, view and sequence with which it may do more than read, `MAINTAIN` from Postgres 17 on too; every column that it may read beside those that are needed; every function that runs with the rights of whoever made it; and of Postgres's own, everything that not everybody had from the beginning, such as `pg_read_file` and `pg_authid`. What everybody may (`PUBLIC`) counts, since it is its own too, and is told as that. What an extension brought is passed over. Not looked at: rights to large objects, which authentik has none of, and a login that owns something whose rights were taken from it and that can give them back to itself. None that `docs/moving` makes is that.
- *In a database from before Postgres 15 the login can do more than read, and that is told.* Everybody may make things in its schema `public`, also after its server was updated or it was moved to a newer one, since `pg_dump` brings that right along. By an operator there, which authentik finds at its next look, whoever has the password of our login does what authentik can, and could be an admin of it from then on. It is no refusal: authentik's own login can live by that right, and whoever took it back to get past a refusal could stop authentik's next update. `everybody_may` says it as it is, the statements say it, and `login-remove.sql` takes away what the login made. Hallkeep's own questions come past whatever lies there. `has_no_end` tells of a login that does not end by itself.
- *An admin who is no superuser makes the login and takes it away,* as on most managed databases. All of each file is done or nothing, so that a login of that name from before is given nothing.
- *A table that hides rows is refused,* since those people would look as if they had no password. So is a view in its place, a column of another type, and a second organization in a schema of its own.
- *A login counts as what it came in as.* A setting of its own can make it another one as it comes in, and one word makes it itself again. So the name in the address is what is judged, and one that becomes another is refused.
- *Nothing in the environment leads elsewhere.* The driver goes to `PGHOSTADDR` whatever the host is, so `localhost` was somewhere else and the password went there in the clear. It is refused when it is set. Of the others that the driver reads, the address and the code set the host, the port, the name, the login, the password, the way and what we are called. `PGSSLROOTCERT`, `PGSSLCERT` and `PGSSLKEY` say whom to trust and who we are, and `PGOPTIONS` is as a setting of the login: whatever it does, the questions about the login are asked after it.
- *TLS with a certificate that is checked, or this machine.* There is no yes to anything between: a database that is closed to the outside, as in most Compose files, comes to this machine with `ssh -L`. An authority of one's own goes into `PGSSLROOTCERT`.
- *Whoever is locked there comes locked, and never by a hash.* `locked` names them. Their hash does not leave the database, nor do the keys of their digits. So it is with everybody who changed or is somebody else. The lock is on the password alone there and a new password does not end it, only an admin does. 2026.8 does not lock.
- *Digits come* only as Hallkeep asks for them: six, every half minute, by a key of 20 bytes. Others are named as `Differ`.

**What is not wiped:** what the driver holds, which are the rows as they arrived and the texts of errors. It is given back to the system and not overwritten. What Hallkeep holds itself is.

**What the tests found.** The question whether a login has the rights of another was written so that it never said yes on Postgres 16 and later (`oid` is a column of both tables). And Postgres quotes the value in its error when it cannot read one, so none of its texts goes any further, only the five letters of its code.

**Tried:** the tests of the database on Postgres 14 to 18. Both releases by `scripts/test-authentik`. Two people get a password in a real authentik, the login is made by the statements, run by one that may make logins and is no superuser, and Hallkeep takes that password by the hash that was read and refuses another. The digits that Hallkeep works out from the key are taken by authentik. authentik's own login is refused, and ours is gone once it is removed.

By hand, a Postgres with TLS: read with its authority in `PGSSLROOTCERT`, refused without it and under a name that its certificate does not have. The tests have that too, with a server that speaks only the TLS of one.

**What the first review found** (2026-12-27): the digits of somebody without a password came by the number alone; `PGHOSTADDR`; `MAINTAIN`; a superuser that becomes a small login as it comes in; an older copy; `login-remove.sql`, which left the login there unless a superuser ran it; statements that went on after an error; `pg_read_file` and `pg_authid`; what a login can do in an open `public`, where the file said that it only reads; and keys of digits that left the database although they did not count; and a second reading right after the first, which failed under load, since the login lets in one at a time and Postgres can still count the one before. It waits its turn now, for 5 s at most. And nothing noticed when a certificate was not checked, or when the reading could write. All of it is above, with a test for each but the copy.

**Not tried:** an authentik behind PgBouncer.

**Decided for whoever is locked there** (2026-12-27): they stay behind and are named. When an owner chooses it, they are brought and turned off here, so that no letter lets them in, and an admin turns them on when that is settled.

**36d shows before the yes** what `everybody_may` and `has_no_end` say, and reminds of `login-remove.sql` once the move is over, on the same day.

**For 36d:** which forms Hallkeep can check is known in `keys` (PBKDF2-SHA256 up to 1,500,000 rounds; authentik makes 1,000,000). The yes rests on `set_at`, and `read` is called again after it.

## For 36d, from the reading of 31-rest (PR 148)

- **Who is brought and the print come out of one reading.** The store takes the caller's word that a person belongs to the print; it cannot know.
- **An address from there counts as shown, and a name there can be an id here.** Wherever people can change their own address or name at the source, somebody could write Kim's before the look. The page says which of the two they can change there, and names whoever changed theirs lately; with that open, nobody is brought by address alone.
- An app that comes after the day of the yes needs another look and another yes.
- Keeping the ids of 10,000 people took some 20 s, and their new sign-ins wait meanwhile: go by portions, and measure it.
- **Whoever is locked or turned off there** stays behind, and the page names them. An owner can choose to bring them, and then they are turned off here too.
- The rounds of a hash come as a number, 0 and 4,294,967,295 too: 36d bounds them before anybody signs in with one.
- The address of somebody who left here is not taken, also when somebody new has it by now, and two ids at one app that differ only in capitals are both left out until one is changed there. The page says both, with what to do (an invitation; a change at the source).
- The log says `member_brought` again on each run for whoever has not come yet, so 36d does not count people by those entries. `brought_password_ended` is the one for a password that nobody used in time.
- Pairs of ids that differ only in capitals are found and named before the yes (authentik's login names can), not after it.

## 36d, before any code

Written 2026-12-28 on top of 36c (PR 149) and 31-rest (PR 148), both still being read. What authentik does is read in the source of 2026.11.1 and 2026.8.7, and nothing here was run. The lead has read it and said yes the same day; what was settled is at the end.

### In which order it goes

| | What | Why there |
|---|---|---|
| 1 | `look`, and mend in authentik what it names | Nothing comes while two people have one address |
| 2 | `people`: prints a link, and brings nobody | It reads authentik and its database, and keeps what an owner is to see, for a day |
| 3 | An owner reads the page and says yes | See below |
| 4 | `people --move ID`: brings the people | It reads both once more, since a hash is kept nowhere between |
| 5 | `plan` and `apply`: the groups, then the apps | A file gives access only to members |
| 6 | `people --move ID` once more: keeps the ids by which those apps know people | They are kept for an app that is here, and before anybody opened it here. By the same yes, while its day lasts |
| 7 | `login-remove.sql`, and the end of the token | On the same day |
| 8 | `check`, and one app after the other | As in 36b |

`people` runs at Hallkeep's own machine, with its database and its key ring, since it seals the keys of digits. The password of authentik's database comes in `AUTHENTIK_DATABASE_PASSWORD` and never by a flag. **Without that database nothing is refused:** everybody comes without a password, and the page says that all of them need a letter.

An app that comes after the day needs another look and another yes. Until its ids are kept, `check` says of it that it takes everybody for somebody new.

### What the page shows before the yes

One page, for owners alone, by its link. What can go wrong for good stands first. Everything has its number, and each number its names. **Only what is there is shown:** a heading with "none" below it is left out, so a small firm with nothing odd reads the question, the people, how they get in, the sentence on ids, and the yes.

1. **The question.** "Bring 187 people from authentik.example.com to Northwind Dental?" When it was read, and until when a yes counts.
2. **What you say with a yes.** "Each of them signs in here with the address below, and you say that it is theirs." All of them with name and address, as they stand here afterwards. No app is told an address before they say themselves that it is theirs (R43).
3. **Look at these first:**
   - Whoever changed their own details in authentik, as far back as it still knows, newest first, with the day, the name, the address and what they sign in as there. authentik does not say what of it they changed. What is older than 90 days is folded, with its number.
   - Whoever is a member here already, and by which address. Nothing of theirs is replaced.
   - An app that would take two people for one, by ids that differ only in capitals. No id is kept for it until one is changed there.
   - What everybody may do in authentik's database (`everybody_may`), and a login that has no end (`has_no_end`).
4. **How they get in.** Three numbers: with their password; with their password and the digits of their app; **by a letter that an admin has to start.** Of the last the reasons: no password there, one that Hallkeep cannot check, or something beside it that cannot come. When no mail server is set: "They do not get in until there is one." And after how many days a password ends that nobody used.
5. **Who stays behind,** by name, with what to do: disabled there, locked there, without an address, or able to write their own address there. "Do not invite them by hand: an app would take them for somebody new. Mend it there and run this again."
6. **What people had to pass there and do not here:** each flow that `--let-past` named, with the apps behind it. The yes is to each by its name.
7. **The apps.** Of each: how many can open it there and here, whether its ids are kept, and whether it is told what people signed in as there. "Nobody gets an app by this yes. Each comes with its own file."
8. **What cannot be taken back,** always and right beside the yes: "The id by which an app knows somebody never changes here." Everything else can be: a person can be ended, and authentik is not touched.

Then the yes, with a sign-in from the last 15 minutes. **There is no button for a no:** without an answer nothing happens and it is over after a day. A list of more than 200 names is folded, and one of more than 500 has pages of its own, so that nobody says yes to names that they cannot read. The page has no hash, no key and nothing worked out from one.

**On a later run** the same page begins with what is new since the last one: who comes for the first time, who has another password there and has not come here yet, and whose ids are new. All the rest is folded.

### What it says afterwards, and to whom

| Who | What |
|---|---|
| Whoever runs `people` | **Both numbers, in a line of their own with space around it:** "Brought 180 of 187. 7 were not brought." Nobody is to take the one for the other. Then each who was not brought, with the reason and what to do (`MoveRefused` has the words). For each app whether its ids are kept, and which app is not here yet. The next command. At last the reminder below |
| The owner, at the same link | Who said yes and when. What came of it is in the log and in the list of who has not come |
| Admins, in the console | Who has not come yet, always, in the list of people. **From day 60 on** also at the console's home, with how many days are left |
| The people who come | Nothing. **Nobody is written to unasked.** The guide has the sentences to send them |
| Whoever needs a letter | One, when an admin starts it. It lasts seven days, and an hour for whoever has a role inside Hallkeep by then |
| Whoever comes after their password has ended | At the sign-in page the same as everybody. They ask for a letter there, as with a password they forgot (to try: it is read, not seen) |
| The apps | Nothing |

**The reminder of the second file.** Each run that read the database ends with it, also one that failed on the way, since the login is there until somebody removes it:

> The login hallkeep_import can still read every hash in authentik's database. Once the ids of your apps are kept, remove it today with docs/moving/login-remove.sql. End the token in authentik too.

Where `everybody_may` is not empty: "Until then, whoever has its password can do in that database whatever authentik can." The number of days is `--unused-days`, 90 by default; the page shows it and the yes is to it.

**The last reminder,** when `check` finds no app left and before authentik is turned off for good, names whoever is still locked or disabled there: the ids by which the apps know them are lost with it.

### Who is brought, and who is not

- **Whoever can write their own address there stays behind** until that is turned off, for them or for all. Otherwise somebody writes Kim's address before the look, and the owner vouches for it. Turning it off is one setting (System, Settings) or one attribute of a group, and the refusal names both.
- **Having been able to is told.** authentik keeps an event `user_write` when somebody changes their own details on its page, for 365 days unless somebody set another time. It has all that was saved, and not what of it is new. The page names all that authentik still knows, since an address that was written 100 days ago is no safer, and says how far back that is. *To try against a real one:* that both releases write it, and that what an admin changes there does not look like it.
- **What somebody signs in as there counts only where an app knows people by it,** or is told it. There, being able to write it (`default_user_change_username`, or the attribute) keeps the ids of that app from being kept, and the page says why. The same goes for an app that knows people by address.
- **Whoever is disabled or locked there stays behind.** In 2026.11 the API says it too (`password_locked`), so the look has it without the database.
- **Which hash comes:** `pbkdf2_sha256` with 1 to 1,500,000 rounds, which is what `keys` checks. 0 and everything above count as one that cannot come, and that is found before anything is kept, not when somebody signs in.

### What the yes is to

- **The print** is SHA-256 over a list, one line for each person (id, name, address, what they signed in as, how they get in, the form and the moment of their password), one for each app and person (the id), each flow, and the days. Sorted, with the length of each piece before it, so that no two lists read the same. The list is what `moves.shown` keeps, and the page is made of it. So the page and the print cannot say different things.
- **Who is brought comes out of that list and nowhere else.** `people --move ID` takes the list, works the print out anew, reads authentik, and brings whoever still is as their line says.
- **Somebody whose password is another one since the yes** is brought without it, and named. In a large company somebody changes theirs every hour, and otherwise no yes would ever hold for all. The next yes brings it.
- **Whoever differs in anything else is not brought,** and named. An app of whose ids one differs keeps none.
- Somebody who is new there since then waits for the next yes.

### The three errors that name a wrong cause

| What happened | It says now | It ends as |
|---|---|---|
| `PGSSLROOTCERT` names a file that is not there, or that has no certificate in it | "No database answers there", or "not safe" | Read before anybody is called. `authentik_database_certificate_unreadable`: "The certificate that PGSSLROOTCERT names cannot be read." / "Give the path of a file that this login can read, with a certificate in it (PEM)." |
| `PGSSLCERT` without `PGSSLKEY`, or the other way round | "The database failed", "Its own log says why" | Seen before anybody is called. `authentik_database_half_a_certificate`: "PGSSLCERT and PGSSLKEY only work together, and one of them is not set." / "Set both, or neither if the database asks for a password alone." |
| A password with `/`, `?` or `#` in the address | "This is not the address of a database" | `authentik_database_password_in_address`, as with any other. When the address is not taken and there is a `:` between `//` and the last `@`, it had one |

None of them repeats the path, the address or the password. The third matters most: today that password stays in the shell's history and nobody says so.

### In parts

The guess was 1,500 lines. With the page, the list, who has not come and the letters it is about 2,900 without tests, and 3,500 with 36d-4, so it is cut. Each part can be merged by itself, and until 36d-2 is in nobody can be brought.

| Part | What | Needs | Reviewers | Lines |
|---|---|---|---|---|
| **36d-1 The yes** | `people` as far as the link: who comes and who stays, the list and its print, who changed their own details, the page. The machine reads a move with its list, which has no hash in it. The three errors | 148, 149 | two | 1,100 |
| **36d-2 Bringing** | `people --move`: people, passwords, digits, the ids of apps; what it says afterwards; `check` without its warning where ids are kept; the second half of the guide. A real authentik of both releases into a real Hallkeep, and the "Done when" of 36 for who can open what | 36d-1 | two | 1,000 |
| **36d-3 Who has not come** | The list in the console, its home from day 60 on, letters to several at once. From day 60 on it also names each owner whose password from there stays past its days though nobody has used it, because no other owner can surely get in (contract 31, since PR 157), and says what ends that: another owner signs in, or says that their address is theirs | 36d-2 | two, for the letters | 800 |
| **36d-4 Brought and turned off** | For whoever is locked or disabled there: a member who does not get in until an admin says so | 36e | two | 600, a migration |

**To measure in 36d-2:** the ids of 10,000 people, which held up their new sign-ins for some 20 s. The command compares all ids with each other first and then keeps them 500 at a time. Those that are kept already are passed over, so a run that broke off goes on where it was.

**Before 36d-1 is called done,** somebody who did not build it reads the page at 360 px, with 12 people and nothing odd.

### Settled with the lead (2026-12-28)

- *Whoever can write their own address there stays behind* until that is turned off. It costs whoever moves one switch in authentik.
- *The yes counts for each person by themselves,* and not all or nothing. "It is asked anew when authentik has changed" holds for whoever changed. Otherwise one changed password voids the yes for a whole company.
- *36d-4 waits until after 36e.* `people.disabled_at` is for the whole installation, nothing sets it but SQL, and no admin is told of it. So "an admin turns them on" needs a mark on the membership, which every place that asks who gets in has to read. Until then whoever is locked or disabled there stays behind, and a later run brings them with their ids once it is settled in authentik.
- *Not in the first version:* the clock of a phone that is off (`drift`). Whoever's digits do not work asks for a letter.

### 36d-1, built

2026-12-28. `hallkeep import authentik people` reads, keeps the list for a day and prints a link. An owner reads the page and says yes. Nobody can be brought yet. The list is `MoveList` in `crates/core/src/move_list.rs`, made by `crates/authentik/src/list.rs` and read by the page (`crates/signin/src/moves.rs`) and later by the machine (`Store::move_kept`).

**Decided here, where it differs from the above**

- *The page has two readers, each with a part* (its first reading by somebody who had seen nothing, 2026-12-28). First what the yes changes, and that nothing changes tomorrow; the two servers by their addresses; how many there are, come and stay. Then, framed, what would go wrong for many: an app that would take everybody for somebody new, and people who could open nothing here. Then what only an owner can say, with no word of authentik's in it. Then what whoever runs the move has to do, with authentik's names; the login that can do more than read is the first of it. Last what cannot be undone and what that does to somebody. What is marked is of two kinds, and beside the yes it says how many there are of each. An id that may be another person's is **looked at before the yes**, since a yes settles it for good. Whatever else is wrong **can wait until an app is switched**, and a yes now makes it no worse: nothing is kept that would have to be taken back. An app that more people may open here than there is one of those.
- *Whoever signed themselves up there is named before all else in the owner's part,* since they wrote their own address. So is whoever changed theirs, also when an admin did it while acting as them. authentik knows neither for longer than its log goes back, so the page has how many were made before that, by name.
- *How somebody gets in is said by the rules here and by whether mail is sent,* and not by whether a password comes: with the usual rules a password alone opens no app before a second step is set up, and that takes a code by mail.
- *Whoever came before stands with the address here,* and the one from authentik beside it where it is another by now. Nothing takes over the one from there: an admin changes it here. Whoever came and has left here since stays behind.
- *What an app goes on being told people sign in as is shown person by person,* once for all apps that are told the same of the same people. An app's own ids are not shown.
- *The print is SHA-256 over the list as it is written down,* JSON made from the same type each time, and not over lines of our own with lengths. That is as clear, and there is no second form that could leave something out. What the database makes of the text does not matter, since the print is worked out from the list that is read back.
- *What the print does not hold:* the hash and the key of digits, nor anything worked out from them. It has the rounds of a password and the moment it was set, so another password is another moment.
- *Ids are kept for whoever comes, of every kind that an app there uses,* and not only for those who can open that app today. Where somebody's code makes them, they are kept as authentik told them, so only for those who can open it.
- *An id that somebody wrote themselves is not kept, and it counts who wrote it, not only who can now.* To turn a setting off takes nothing back: whoever took another person's name three days before would keep it for good. So the whole log is read for who wrote what.

  | The app knows people by | No id for whoever |
  |---|---|
  | an id that somebody's code makes | can write or changed what they sign in as, their name or an attribute; changed their address; signed themselves up |
  | the attribute `upn` | has one, and can write or changed it, or signed themselves up. Whoever has none is known by an id that nobody writes |
  | what they sign in as | changed it, or signed themselves up. While somebody can write it, the app keeps no ids at all |

  Whether a page there writes attributes is read from its fields (`stages/prompt/prompts`), but for the language of its pages. A new id is better than somebody else's.
- *Whoever was made before the log begins keeps their id at such an app, and is named there with it,* for an owner to say whether it is theirs. Nobody can know it, and a log is a year long: to take the ids from all of them would take a whole company's things. An empty log means that nothing is known of anybody.
- *Whoever only chose a language has changed nothing* (the lead, 2026-12-28, built in 36d-2a). authentik writes down all that was on the page, so what they sign in as is in the entry too. Three cases, by the values:

  | What the log has | Their id |
  |---|---|
  | They have by now what they had before their first save | Kept, and nothing is said |
  | Otherwise, two times that they saved differ, or what they saved differs from what was before | None |
  | They saved it, and nothing tells what was before | Kept, and named for the owner to say, as with whoever was made before the log |

  What was before: every `login` has what they signed in as and their address, and whoever saves something has signed in. What they are called is in an entry by somebody else about them (`model_created`, `model_updated`). Of an attribute nothing tells it. *Seen in both releases:* `user_write` is left out when nothing changed; the difference itself (`diff`) comes only with a licence, and not for a page of one's own.
- *An app that knows people by an id nobody writes and is also told what they sign in as keeps its ids.* By its own setup authentik tells that to nearly every app, so otherwise a company that signed itself up would lose everything everywhere. Whoever wrote theirs is marked in the list of what the apps are told, to be looked at before the yes.
- *Whoever cannot open an app there loses nothing in it, and is not said to.* Their id is left out all the same, in case somebody gives them the app later.
- *An app keeps no ids when it knows people by what they sign in as, or is told it, and somebody who comes can write theirs.* The same where authentik does not say whether it is told ("Include claims in id_token" is off), since what is kept is kept for good. Of an app behind a proxy or with SAML nothing is kept, and the page says so.
- *Two apps that show digits, or more, for one person:* a letter. Hallkeep takes one, and nobody can say which phone they still have.
- *What somebody signs in as there with letters that cannot be seen,* or that reads the same as another's: they stay behind, and it is said before the yes.
- *An address that is somebody's in another organization is not told on the page* (R43). Only bringing them refuses it.
- *Owners whom an earlier run brought and who have not been here yet are named,* also when they do not come this time or are gone from authentik. Just those are named whose password from there stays past its days, since no other owner counts as able to get in (contract 31): one test holds the two together.
- *With nobody to bring, no owner is asked,* and the command says why each stays.
- *The command names no refusal of authentik's database without the reminder* of `login-remove.sql` once a login was given, also when it failed.
- *A list of more than 200 names is closed and one of more than 500 has pages of its own.*
- Of whoever is disabled there the page has what they sign in as, and not their name.

**Tried against both releases:** authentik writes `user_write` when somebody changes their own details on its page. An admin's change of somebody's name, a password that an admin sets and a company of 200 that is filled in over the API do not look like it. Whoever signs up on a page there is in it with `created`, by their own number. An attribute is in it in one `attributes` with the others, whichever way its field is written: `{"upn": "...", "settings": {"locale": "de"}}`. An admin who acts as somebody is the one that the entry names, with the other in `on_behalf_of`.

**What 36d-2 has to do besides**

- On a later run, "whose ids are new" is not said yet; who comes for the first time and who has not been here is.
- *A log with a hole in the middle.* Somebody can take entries out of it, or a time of it, and its first entry says nothing of that. Hallkeep takes it as whole from there on.

## 36d-2, before any code

Written 2026-12-28 on top of 36d-1 (PR 167). Read in the code that is there; nothing was run.

### In three parts

| Part | What | Needs | Migration | Lines without tests |
|---|---|---|---|---|
| **36d-2a The people** | `people --move ID`: reads authentik once more, holds each person against the line that the owner read, brings whoever still is as it says, and tells both numbers. The files for `plan`, with only those in them who were brought. The rest of the page's words | 36d-1 | none | 900 |
| **36d-2b The ids** | The same command once more, after `apply`: keeps the ids of the apps that are here by then. `check` without its warning where they are kept. "Done when" of 36 against both real releases: who can open what, and one app that signs the same person in to the same account | 36d-2a | none | 700 |
| **36d-2c Taking it back** | An owner takes back a yes, and the people whom it brought and who have not been here | 36d-2a | 0051 | 600 |

Each can be merged by itself. After 36d-2a people can sign in here and open no app that came over, so nothing of an app's can go wrong. Until 36d-2b is in, the guide says to switch no app, and `check` says of each that it would take everybody for somebody new.

### What one yes makes, in which order

1. **The yes is held against what is kept:** the list of the move, its print worked out anew, whether an owner said yes and still is one, and whether its day lasts. Otherwise nothing is read at all.
2. **authentik and its database are read as before the yes,** and a list is made of it by the same code. Only what an owner read is compared: name, address, what they sign in as, ids, how they get in. Who is here already is left out of it, since our own first run changes that.
3. **One person after the other,** each in a change of their own: the person, the membership, who they were there, the password as it is there, their digits sealed with our key. All of that or nothing of them.
   - Another password than at the yes: they come without it, and are named.
   - Anything else is another: they do not come, and are named.
   - Whoever has written their own details since the yes: the same, since their line does not hold any more.
4. **What it says:** "Brought 180 of 187. 7 were not brought.", each of the 7 with the reason and what to do, the next command, and the reminder of the login to the database.
5. **The files** (`--into`), with the groups and apps as `look` writes them, but only with those who are members now. `look` cannot know that, and `apply` refuses a file with anybody else in it. It writes over no file that somebody changed.
6. `plan` and `apply`, by whoever has a key, as for any other file. Not by this yes.
7. **The same command once more: the ids** (36d-2b). For each app that is here: whom the list has, who is a member, and whose id authentik tells today as it did then. If one differs, that person is left out and named, and the others are kept. *This changes what was agreed* ("an app of whose ids one differs keeps none"): in a company of 200 somebody's always differs, and whoever is left out starts from nothing either way. For an app that knows people by what they sign in as or by code it stays all or nothing, because there one that differs can mean that two were changed for each other.
   All of an app's ids are compared with each other first, and then kept 500 at a time.

Nobody is written to at any point.

### Broken off halfway

| It stops | What stands | How it goes on |
|---|---|---|
| While authentik is read | Nothing is changed | The same command |
| Among the people | Whoever was brought is whole, and can sign in. The rest is not here | The same command within the day. Whoever came is passed over, unless they have another password there by now and have not been here |
| Before the files | People without groups or apps: they open nothing | The same command |
| Among an app's ids | Some of 500 each are kept. The app must not be switched, and `check` says so with both numbers | The same command: those that are kept are passed over |
| The day is over | All of the above stays | A new list and a new yes. It shows whoever has come as "copied before" |
| The machine was started twice at once | Each person is held while they are brought, so nobody is made twice | Nothing to do; the second one says "came before" |

No record is kept of how far it is. What is there says it.

### If the owner changes their mind the same day

| When | What is taken back | What stays |
|---|---|---|
| After the yes, before the command | The yes. A button on the page takes the move away, and the command then says that nobody agreed | Nothing |
| After the people | On the same page: whoever this move brought, who has not been here, has no role and was given nothing by hand, is ended. Their password and digits go with them. By a sign-in from the last 15 minutes, as the yes | Whoever has been here, or was a member before. They are named, and an admin ends them one by one |
| After the files | Nothing more by this. Groups and apps are taken out by a plan or by hand, and whoever is ended is out of them | The apps, open to those who are left |
| After the ids | **They go only with the app.** As long as it is not switched, take it out here and bring it again: that is whole, since nobody has opened it through us | Once it is switched and somebody has opened it, its ids are for good |

**What it needs beside a button.** Whoever is ended today is "came from there before, and left here since", and no later move brings them: so taking back would shut them out of ever coming with their ids. So `known_elsewhere` gets a mark that they were taken back, and the next move brings the same person again. That is 0051.

Until 36d-2c is in, the page says too much with "All else can be undone. You can remove anybody at any time": whoever is removed can only be invited after that. 36d-2a puts it right in words.

### What is still open

- *A log with a hole in the middle* cannot be seen in its entries. authentik counts them by six hours (`events/events/volume`), for a time of its own at most. To look at: how far back that goes, and whether days without any entry are worth a line for whoever runs the move. It can be a quiet week as well.
- *The ids of 10,000 people* held up their new sign-ins for some 20 s. To measure with 500 at a time.
- *A yes for ids that nobody can check.* The page is to say who checked them: whoever runs the move. How they can: 36d-2b prints for each app three people with the id that is kept and the one that the app has, to compare in the app itself.

### 36d-2a, built

2026-12-28. `people --move ID` in `crates/hallkeep/src/moving/bring.rs`. Whether somebody still is as the owner read them is judged by `crates/core/src/move_held.rs`; who changed what is read by `crates/authentik/src/changes.rs`.

**Decided here, where it differs from the paper**

- *Whoever saved their own details since the yes, and is the same as before, comes.* The paper left them out. Their name, address, what they sign in as and their ids are held against what the owner read, and nothing else could have changed what comes.
- *A letter at the yes stays a letter.* Whoever had no password that could come, and has one by now, comes without it: no owner read of it.
- *An app that was added since, or a person who was,* changes nothing for those who were read. They need another page.
- *`--let-past` and `--unused-days` are taken from what was agreed,* and refused beside `--move`.
- *The key ring has to be the one of this database.* It is looked at before anything is read there, also when nobody has digits.
- *Files that are there already* are left when something else is in them, and named. A missing one is written. So the same command goes on after it was broken off among the files too.
- *Somebody who signed themselves up on a page without `upn`* keeps the id of an app that knows people by it: the log has what was on that page.
- *"In 1 app everybody finds their own things again"* no longer stands over an app that nobody who comes can open here.
- *What the second reader of 36d-1 found last* (PR 167), which had to be in before anybody can be brought:
  - Bringing somebody keeps what they sign in as there for good, and an app can be told it. So whoever may have written theirs is marked "Look at this before you say yes", and stands first in the list of the names. That is also whoever was made before the log begins, and it is said as well for an app of which it is not settled yet whether it is told the name.
  - At an app that knows people by their address, whoever wrote their address themselves is named beside it. The id is kept, because whose an address is is just what the owner says.
  - Neither "everybody finds their own things again" nor "everybody else finds" them stands at an app where somebody is in doubt, by the id or by what it is told that they sign in as.
  - All that is marked is in the print, so a yes is to the marks too.
- *Whoever wrote something else and has by now what they had before* is as if they had written nothing, also when an admin put it back. A sign-in before their first save tells it. Where none does, they start from nothing as before: safe, and a loss. A sign-in that failed tells nothing, since its name is what somebody typed.
- *A yes counts for the page of the same version alone.* The list has the number of its page (`MoveList::PAGE`), one more whenever the page names more before a yes. A page of 36d-1 has none: it is not shown any more, and brings nobody.
- *A brought password that is used in the moment in which it ends* stays (from `docs/later.md`, found at PR 148).

**After its first readers** (PR 180)

- *Digits have the number of their app.* The list said only that somebody comes with digits, so another app put in the place of the one that the owner read of came over in silence. authentik counts its apps and gives no number twice, and the login of docs/moving reads that number now. Whoever made that login before makes it anew.
- *The same command twice at once* said of people who are here that they did not come. Whoever finds that somebody came as another looks once more who that is.
- *Everybody who is left out is named,* also when nobody comes.
- *In the files are those alone of whom the owner read that they come,* and who came by their id there. By an address alone, somebody who was added since would have put the member who has it here into their groups. Whoever else would come by now is named.
- *What somebody signed in as when they came stays,* and the page said the one of today. It says both now, asks to look before the yes, and an app that is told sign-in names keeps no id of them. So the page has the number 2. **How it is put right:** if the one that stays is their own, it is given back to them in authentik and the list is read again. If it is somebody else's, nothing here can change it until 36d-2c, and the page says not to switch such an app before. 36d-2c has to let go of the name with the person.
- *The guard for an address that is somebody's elsewhere* could be taken out and nothing changed, since the table refuses the same. What it does is to say so before anybody is written down, and that is what is tested.

**After its second round** (PR 180: an owner who read the words cold, and the page)

- *No app can be switched yet* stands in a frame on the page, since this part copies people and not the ids. What the page says of apps is how it will be. 36d-2b takes out the frame, the first sentence over the apps, "This version does not do so yet" under "What cannot be undone", and the same in the guide.
- *A password that is changed there after the copying does not follow.* The page and the guide say so, and to bring everybody again shortly before the first app.
- *What is marked is open, and there is a link to each from beside the yes.* All four lists of whoever may have written their own address are marked now, not only the one of whom nobody can tell: the others are the same doubt, with more known.
- *One answer for whoever was ended here:* an invitation, and an app may take them for somebody new. Whoever is only disabled there is turned on there.
- *When the database goes away while the command opens it,* it said the words for a Hallkeep that starts. It says now that nobody was brought by it, and to give it again. A test met this by chance: it took a command that was killed for the next one, because Postgres wakes whoever sleeps for a moment when any database goes.

**What the page says of undoing** is true for 2a alone. With 2c, "whoever is removed is not copied a second time" and "tell whoever runs the move" change.

**Tried:** the real program, killed while the third of six was being written, and the database shut at the same place: two were here whole, nothing of the third, and the same command brought the rest. A database that is gone only for a moment is asked again by itself. Between the look and the doing one person each got another password, address or name, was disabled, locked, or allowed to write their address, and one was added. The files were planned and applied as they were written. Somebody signed in with the password and the digits from there. The authentik in these tests is one of ours, with a real Postgres and the login of docs/moving. A real authentik into Hallkeep is the "Done when" of 36, in 2b.

### 36d-2b, built

**From the readers of 36d-2a, before it goes up**

- *What an app is told comes from what is true now, for everybody who came.* An id is kept only of whoever comes by today's list with the same sign-in name as in the one that the owner read: whoever stays behind, is disabled or is gone gets none, by the yes from before or by a new one, and there is a test of each. The list has these too now, where the name that is kept here is not the one there or can no longer be held against it, so the page and the command name them. So the page has the number 3.
- **A demand on 36e, which switches apps:** while the name that is kept of somebody who came and theirs in authentik differ, an app that is told sign-in names is not switched. Nothing holds anybody to it here: it is a sentence on the page, in the command and in the guide, and Hallkeep does not see when an app is switched. So `hallkeep import authentik check APP`, which the guide has before every switch, has to stop at it.

2026-12-28, on top of 2a. The same command keeps the ids: `crates/hallkeep/src/moving/ids.rs`. Whether an id is still the one that the owner read is judged by `crates/core/src/move_held.rs`.

**Decided here, where it differs from the paper**

- *All or nothing is for apps that know people by what they sign in as, or by code.* An app that knows them by another id and is only told the sign-in name goes person by person: whoever has another one there by now is left out and named.
- *The sign-in name with which somebody came stays* (until 36d-2c). It is kept once, for all apps. If they have another there by the next page, an app that is told it gets no id for them: it would be told the old name with the new id. The owner and whoever runs the move both read it, so the page has the number 2, and a yes to a page of 2a brings nobody: it takes a new page.
- *All ids of an app are looked at first,* against each other and against what is here. Whoever is refused is named, and the others are kept, 500 at a time. If somebody opens the app from here in the meantime, they are left out too.
- *`check` names whom an app takes for somebody new,* among those who can open it here, and says nothing of ids where there is nobody. The API says it of each who can open an app (`known_before`). The console does not show it.
- *Three people to compare are the first by name,* so a second run shows the same three.

**Found on the way: no app was told a sign-in name.** It was decided that `preferred_username` goes out to an app that was told it there, and the store has kept who that is since 31. But nothing sent it, and the page of 36d-1 says "goes on being kim there". It goes out now with the scope `profile`, or when it is asked for by name, and only with a name that was brought for that app. Everybody else has none, as before (35b).

**Measured** in the store, in a build for tests on a loaded machine, three times: the ids of 10,000 people at one app take 15 to 16 s. New sign-ins of these people wait for one portion of 500, 0.7 to 0.8 s in the middle and 1.5 s at most. Before, they waited for all of it.

**"Done when" of 36:** `crates/hallkeep/tests/moving_real.rs`, run by `scripts/test-authentik` on an authentik of its own after the reading. It does what the guide says, by the program alone: 200 people, 7 groups in groups, 14 apps, two people with one address, which has to be put right first. Green against 2026.11.1 and 2026.8.7:
- 2,800 pairs of a person and an app. Nobody can open an app here who could not there. 911 pairs of people who came differ the other way, and each was on the page: an app that decides by code or turns people away in its flow, or one that no file brings (SAML, LDAP, a mere link).
- 1,970 ids at the apps, each held against what authentik tells the app that day.
- One person signs in here with the password and the digits from there, and three apps are told the same `sub` as authentik tells them: two by a hash, one by the address.
- With 200 people the look, the bringing and the ids took about a minute each on 2026.11, and between two and three on 2026.8, nearly all of it authentik's.

**From the first round of 36d-2b's readers**

- *An id that is kept can be another person's by the time an app is switched:* Kim had `desk@`, and Lee has it by now. The page said that everybody finds their things, the command that Kim starts from nothing, and `check` that all are known again. All three are held against today's now, by one function (`MoveList::kept_otherwise`). The page and the command name whoever is known by another id, and who has theirs by now, with "do not switch this app". Whoever is there no more is right as they are, until somebody else has theirs. Where authentik does not say what it tells the app today, that is said.
- *Whoever would get an id that is kept for somebody else* is on the page too, among those who start from nothing.
- *`check` compares no ids and says so.* It says of how many one is kept, and never "there is no difference" where there are any. How it gets to compare them is below, for 36e.
- *The command counts everybody of whom the owner read,* also those of whom the page said that no id can be kept, and names them with the same reason.
- *"No ids are kept" stands only where there are none.* Otherwise it says how many are there from before. What is said of an app comes from what is in the database after the run, and not from what the run did.
- *Whoever opened the app through another organization* is seen across the walls, by their sign-ins to it, also after it was closed to that one. They are left out as whoever opened it from here. Such a sign-in is deleted a day after its end, so before that the command says when not to go on. A mark that lasts would have to be kept for everybody who opens any app, and is not built.
- **Is a wrong id put right by the next yes, as the name is? Yes,** as long as no app was told of the person by it: built with the name in 36d-2c, where what an app was told is in the database for good. An owner sets no id by hand: they could only copy what the page can read by itself. An id that an app was told stays, and then the app is not switched, or the two are joined in the app.
- *Found on the way: the second page for a large company was never made.* For 10,000 people who had come, asking whom of them the organization knows took more than 15 s and was broken off: behind the walls Postgres went through everybody for each of them. It takes 0.15 s now, all ids that are kept are read in 0.1 s, and a test counts what is read.

After it: the whole suite, the page in the browser, and "Done when" against 2026.11.1.

**The demand on 36e is wider by this:** `check APP` stops where the **id** that is kept is not the one of today, and not only where the sign-in name is. The API gives nobody the ids for that. `check` sends what authentik tells the app of each person today, and is told of whom another one is kept, of whom none, and of whom an app was told already. It takes the right to manage the app, in the organization that the app is of. So no id leaves Hallkeep, an agent that may read learns none, and whoever guesses learns only what the app itself would tell them.

**What it does not show:** no real app was switched. That an app finds somebody's things by the same `sub` is taken from what authentik tells it, and the app here is one of ours. The ten apps of `scripts/try-app` have still to be tried with an id from elsewhere before the guide names them.

## 36e-1, `check` says whether to switch an app: built

2026-12-29 (branch `36e-check`, no migration). `POST /apps/{app}/people/known-again` (`crates/api/src/known_again.rs`) takes for each person what authentik tells the app today, and says one thing of each. It changes nothing and takes the right to manage the app, in the organization that the app is of. `hallkeep import authentik check` asks it for everybody who can open the app there and is a member here.

| Of a person | Means | What the command says to do |
|---|---|---|
| `same` | The app is told the same id from here, and the same sign-in name if it is told one | |
| `none_kept` | None is kept, and nobody saw them open the app through this organization | A new page, which says of whom it can be put right. Until then nobody opens the app from here |
| `another` | The same, and another one is kept | The same |
| `told_already` | The app was told of them through this organization, and not that | Join the two in the app, or leave it with authentik |
| `somebody_else` | They came as somebody else than has their address there now | Give each the address here that they have there |
| `from_there`, `only_here` | Nothing was sent of them, since nobody there has their address alone and can open the app. The first came from there | See below |

With one of the four that are not `same` it says "Do not switch this app". The same where a mapping there tells the app another sign-in name than the one that somebody signs in with (`named_otherwise`): Hallkeep never tells that one, so no page puts it right.

**Whoever can open the app here and was not found there** holds it up when they came from there, or when authentik knows their address: it says "Do not switch this app yet", with their names. Whoever only joined here does not hold it up.

With nobody who was looked at and can open it in both, or where nobody can be asked (a proxy, SAML, a link, authentik fails), it says that it is not known. A yes says how many it is about, and names whoever can open the app here or there and was not looked at.

**Decided here**

- *`somebody_else` is a fifth answer, which the paper did not have.* People are found by their address. Lee has Kim's old address by now, and with it the id by which an app that goes by addresses knew Kim. Held against Kim here, it was the same, and the first version said yes. So the command also sends who has the address there, by authentik's own id of them, and the server compares it with who came. A new page does not mend this, and the right address does.
- *It ends with 11, which is new,* and not with 6: 6 is an error on standard error. This is an answer, on standard output, as with 9. 0 means a yes of every app, so also where it is not known it ends with 11. *An app that is not here yet* ends with 11 when it is named, and a look over all of them passes over it: before an app is here nobody asks whether to switch it, and the look names it. Other differences, such as who can open the app, do not change the code: they are named as before.
- *A yes with people who were not looked at still ends with 0,* when they only joined here or are no members here. With another rule no app of a company that hires would ever be ready. The number and the names are in the answer (`not_looked_at`).
- *What somebody did through another organization is in no answer about them.* An organization would learn from it which of its members belongs to that one. So `told_already` rests on what this organization has seen itself, and neither on the sign-ins of the others nor on `told_at`, which both would set. It costs something: whoever opened the app only through another one can be known to it by another id, and is said to be the same. In its place the command says beside its answer, for everybody alike and also beside a yes, that the app is open to others too, that this cannot be seen from here, and to ask them or look in the app. Where the app was open to another one and is closed to it since, the command does not say so: it sees only to whom it is open now.
- *Where authentik does not say whether an app is told sign-in names,* they are compared as if it were.
- *A key that is good for other apps alone* gets no answer about this one (`other_apps`).
- *`ids_kept` and `new_to_it` are gone from the JSON,* since they said that an id is kept and not which. `check` needs a key that may manage apps now, where one that may read was enough.

**Tried** against a real authentik 2026.11 with 200 people: of the ten apps with ids that are kept, `check` says of four that they can be switched. Of six it does not know, since nobody can open them here yet, as the page announced. No app was switched: that is 36e-2.

**What it does not see:** what the app itself has. The guide says to compare three ids in it. Whoever opened the app only through another organization, as above. And it compares the id and the sign-in name alone, and says so: an app that finds people by their address is told none until they have said that it is theirs.

**First round of the readers** (hk-r13-1 on whether it says yes wrongly, hk-r12-1 on who learns what). Mended as above: whoever was not found there did not hold a yes up (Kim has another name there, and with it another sign-in name and another address); the sign-in name was taken to be the one they sign in with, whatever a mapping makes of it; "it is told the same", which was so of the id and the sign-in name only; an answer told who opened the app through another organization; a key for other apps got answers about this one; and a look over all apps ended with 11 for those that are not here yet.

## 36e-2, the apps there and back: all ten

`scripts/try-app --move APP` runs an authentik beside a Hallkeep and the app, all in containers of their own, and goes by the guide alone: two people sign in through authentik and one leaves something, an owner says yes, the ids are kept, `check` says yes, the three settings are changed, both sign in here with the password and the digits that they had there, and then all of it back. Each time what was left has to be there for the one and not for the other, and the app's accounts have to be the same ones. What is said of an app is in `tests/browser/apps/move/APP.ts`, the way in `move.spec.ts`. By hand, 5 to 7 minutes for each, and 3 GB of memory more than without `--move`.

| App | authentik told it | There and back |
|---|---|---|
| Grafana 13.4.1 | a hash, as when nobody chose otherwise | Yes, by the settings alone |
| Paperless-ngx 3.6.3 | the address | Yes, by the settings alone; `provider_id` has to stay |
| Gitea 28.5.0 | the sign-in name | Yes, by the settings alone, once Hallkeep does not ask PKCE of it |
| Forgejo 17.0.5 | the UUID | The same |
| Portainer 2.45.6 | a hash, but it goes by the address alone | The same |
| Nextcloud 35.0.4 with `user_oidc` | a hash | Yes, by the settings alone |
| Immich 4.0.1 | a hash | Yes, by the settings alone |
| GitLab 19.7.0 | a hash | Yes, by the settings alone, without `omniauth_auto_link_user` |
| Home Assistant 2026.12.3 with `auth_oidc` 1.4.0 | a hash | Yes, once its file of accounts is changed, by [a script](../moving/home-assistant.py). It was seen to refuse before that, both ways |
| Vaultwarden 1.38.0 | a hash | Yes, once its own link to the old issuer is changed. It was seen to refuse before that, both ways |

- *Vaultwarden does not need its database touched,* as the paper had thought. Its admin page takes the link away, person by person, and it links them anew by the address. The database was tried on the way there, the admin page on the way back.
- *That it is the ids that do it* was tried once by hand: with other ids kept, Grafana refuses ("User sync failed") and Paperless-ngx offers to make a new account.
- *`check` said yes for Vaultwarden, and it let nobody in.* It compares what the app is told, and no app can be asked what it keeps. So the yes names the guide's table by now, "What each app needs".
- *Home Assistant is the one that needs its own file changed.* The paper has such an app as "named as that, and no failure of 36", and it is named. As it can be done in a minute, there is a script for it, and the trial goes by that. Without it, and without `require_existing_user`, everybody would silently start from nothing. That follows from how it is written; the trial has the setting on, and sees it refuse.
- *Three cannot use PKCE,* and were turned away here after the switch ("This app has to use PKCE"). `look` says so by the template, before the switch. It is not turned off by itself, since `look` knows an app by its name alone.
- *GitLab's first three trials were red twice,* and not by the move: it answers with its old settings, then starts its parts anew and drops what it was asked meanwhile. The trial waits by now until it says "gitlab Reconfigured!", and the guide has it.
- *GitLab as authentik's own guide sets it up* has `uid_field: 'preferred_username'`, so it goes by the sign-in name. That was tried once by hand, there and back, and works as well: Hallkeep tells whoever came with a sign-in name that one, and `check` compares it.
- *Of two accounts at Home Assistant the earlier one in its own list is theirs,* there and back. Which login server it is by does not tell. The script goes by that only while the file is in the order in which Home Assistant writes it. Otherwise it names neither.
- Not tried: somebody who says "Not now" when they are asked whether their address is theirs, groups that give rights in the app, and an authentik 2026.8.

Left: somebody who has only the guide. `scripts/try-app --move --stop APP` ends for them once two people are in by authentik, with an empty Hallkeep beside it, and says where everything is and how to take it down. What the guide has to say it does not. In Grafana somebody is an admin by a group there, and the trial goes by that too, there and back.

## 36e-3, what somebody was told who had only the guide: built

Somebody moved Grafana, Gitea and Home Assistant there and back with `docs/moving` alone, and then once more in a hurry. Nothing was lost where every step was done. This is what was said wrongly, or not at all, and what it is now.

- **An admin silently was none any more,** since the group that made them one has another name here. `check` names every group of those who can open the app that is called otherwise here, or that is not here, and ends with 11 until somebody has noted it (`--noted groups`). It cannot see into the app, so it does not say that it was done. An app whose template reads no groups is not held up by it.
- **An app that needs more than three settings got a plain yes.** A template says so now (`moving`): Home Assistant's file of accounts, Vaultwarden's links. `look` says it with the settings, and `check` wants `--noted accounts`.
- **The ids could be passed over.** That step has a number, and `hallkeep app new-secret` makes none for an app that people from authentik can open, that nobody has opened from here, and at which no id is kept. `--without-ids` is for one that never was at authentik. The server refuses it for all since the first round, below.
- **"That cannot be put right here" was not so.** Removed, applied from its file again and with the ids kept anew, the app knows everybody. The guide says how and what it costs.
- **After that the command failed** ("The database refused this (decode)"), and so did every new page. The ids at an app that was removed stay for 30 days, and `ids_kept` read the app's name, which is gone. The test for it does what was done by hand.
- **Nothing was in the log,** because a command at the machine is a program of its own, with no log. It writes what it logged after its error now, or as `log` in JSON: the kind of fault, the column, and where in the code. It never has the text of the error, which can hold a value of the row.
- **The page said that all come, and the command left the owner out.** The page went by whether somebody said that the address is theirs. The command also asks whether it was shown, and so does the page now. Both say what ends it. `hallkeep vouch` does only where they typed the address here themselves: of one that an admin wrote, only they can say so.
- **The warning about a configuration file** said that the next plan changes back what it does not name. What a file named is not kept once it was applied, so the warning says "if it says anything of what was changed".

**First round (hk-r11-1).** Three things were not so:

- *`check` said yes though an admin there was in no group here,* or somebody here in one that they are not in there. It compared the names of groups, and who is in them only when no app was named. Now it names whoever can open the app, is known in both and is in a group on one side alone, with the command that puts it right, and ends with 11. `--noted groups` does not lead past that. `--noted members` does, for a difference that is meant, and the command proposes it only beside the way to mend it. Whoever joined here meanwhile, or whose address several have, is in no such line: they are named already.
- *"Add the app anew" was the advice for somebody with another sign-in name there too.* The name that an app was told stays when the app goes, since that app may still run. So they then had no id at all, and the client id and secret were gone. The server tells the two apart (`told_another_name`), and `check` says to give them the name of before again there, or to leave the app.
- *The button in the console made the secret that the command refuses.* The server refuses it now (`ids_not_kept`, 409), for the command, the page and the API, unless it is sent `without_ids=true`. No tool of an agent makes a secret. It is refused only where people came from another login server and can open the app, none of them has an id there, and it is open to no other organization, for which no ids are kept anyway. (That somebody opened it ended this at first: 36e-4, below.) When some have an id and others not, the secret is made, and the answer says for how many there is none. An agent that has to ask for its risky changes asks for this one too, however few have the app, and whoever says yes reads what it means.

**Decided here.** *A move counts as going on for as long as somebody who came by it is here.* The pages that an owner said yes to are gone after a day, and apps can move over months. So an organization that is long done can meet the question once more: at a new app that nobody has opened yet and whose first secret was lost. It is one tick. *A file that sets a secret was not held to it:* that was wrong, and 36e-4 ends it.

## 36e-4, the same guard on every way to a secret: built

Whoever went the road a second time got past the guard twice, and the first time shut everybody out of Grafana.

- **A file gave the app a secret without a word.** An app that is here gets none by a plan either while it would know nobody again: `ids_not_kept`, from the one place in the store that decides it for both (`ids_for_a_secret`). It is asked when the plan is made and again when it is applied, and counts whoever can open the app once the plan is done, so a file that gives access and a secret together is refused too. `hallkeep plan --without-ids` leads past it (`without_ids` in the API), and an agent that has to ask waits for a yes as before.
- **An app that the plan makes can have no ids yet.** It goes through, and plan and apply say that its secret is put into it only after `people --move` and `check` (`secret_before_ids`). A new app without a secret is not led to put one into the file, where people came from elsewhere.
- **One early sign-in turned the guard off.** Now whoever opened the app from here without an id counts as not known, as in `check`, and the refusal and the note say how many they are. *The server cannot count one thing that `check` does:* an id that was kept and is another in authentik by now. Only authentik knows that, so the note sends to `check`.
- **Off, a new secret, on again** went past it, also for an agent that has to ask, and so did a secret before anybody had access (found by the reader). Who can open an app is counted as if it were on. Where nobody at all has access to it, everybody who came counts, since each can get it the moment after. So an app that is new to an organization with people from authentik, and has no access yet, is refused too.
- **`apply` says what is so as it is done,** not what the plan saw: ids kept since are not named as missing, and ids that went since are.
- **A new secret that waited for a yes was lost** (found by going the road a third time): the one before was dead after the yes, and the new one had been shown nowhere. It is made when it is asked for now, as a key and an agent's invitation link are. The answer that says that it waits has it, only its hash is kept with the request, and it is good after the yes alone. Until then, and after a no or a day without an answer, the one before goes on. The new key of a front check's proxy was lost the same way, and is mended with it. A request that an older version kept has no hash beside it: a yes to it changes nothing, and the agent asks again.
- **`hallkeep app add` gives a secret and says what the console says,** in text and JSON: whom the app would not know again, and that nobody is to open it before `check` says yes (`ids_missing`).
- **`people --move` keeps ids only at an app that has the short name here that is in its file from there.** The refusal and the plan say so, with the way out.
- **The console said "sign in once under Try it"** for an app that knows nobody yet. It says now that nobody is to open it before the ids are kept, and shows the note on ids beside a new secret.

**Decided here.** *When more have opened the app from here than have not, it is in use, and its secret is not refused,* only noted. An app that never was at authentik would otherwise be refused at each new secret for as long as the organization lives. *An app in a plan that takes the place of one that was removed is a new one.*

## 36d-2c, the name: built

2026-12-28, on top of 36d-2b (branch `36d-name`, migration 0051). Of the paper below, the lead took the sign-in name alone. **Taking back people and taking back the yes are not built:** a yes does nothing until somebody gives the command, and ends after a day, and whoever was brought by mistake is ended as anybody else. They are a row in `docs/later.md`, with the paper below as its spec. So 0051 has no `brought_by` and no `let_go_at`, and the page promises only what an owner can do today.

**What it does.** The page has the number 4. It names whoever has another sign-in name in authentik by now with both names, marked to look at before the yes. With the yes the command gives them the one there, before anybody new comes, and then puts right the ids that were kept of them and that no app was told. Whoever keeps theirs is named with the reason, by the page and by the command:

- **an app was told it already.** The page has the app's name. That app knows them on by the one here, so it is not among those in which they start from nothing.
- **somebody else here has the new one, or one that reads the same, and keeps it.** That can be somebody who was ended here.
- **they can change theirs in authentik themselves.** The paper did not have this one. Whoever may write their own name could otherwise take the free name of somebody who left, and an owner cannot see that they wrote it a moment ago.
- **they stay behind, are disabled or are gone,** as before.

**Decided here, where it differs from the paper**

- *That an app was told of somebody is kept with their id at the app* (`app_person_ids.told_at`), written with the sign-in and before the app hears of it. The paper went by `app_sessions` and `last_opened`. The first goes a day after its end, the second with the log, and after that the name of somebody whom an app has known for years could have been changed. It also sees who came through another organization. An account in the app counts from the moment at which the app is told an address for it. Since 0082 it also counts for everybody once the app is open to others ("An app that is open to others").
- *An id from before 0051 counts as told where nobody can say.* The migration goes by the sign-ins, `last_opened` and the accounts. The second goes with the log, which can be kept for as little as 30 days, so an id that is older than that counts as told also without a trace.
- *It is no mark for everybody who opens an app.* It stands with an id that is kept, and whoever opened the app through another organization before that has none yet. For them each sign-in to any app would have to leave a row for good, also of people whom no move brought. That is not cheap, so what 36d-2b leaves open there stays open, and the command says when not to go on.
- *An app that knows people by their sign-in name counts as one that is told it,* also when it gets no `preferred_username`.
- *Any id that no app was told is put right,* not only one that is made of the sign-in name: also one that is made of an address. The page says for each app for how many, and of whom it stays. It goes by the same rule as the store (`who_waits_in_vain`, in the core). The command says of whoever is still known by another id whether the next yes helps.
- *Two who have each other's names or ids are put right at once.* Whoever waits for somebody who stays as they are waits in vain, and so does whoever waits for them (`who_waits_in_vain`). A name that is let go of can go to somebody new by the same yes.
- *An id that an app was told goes only with the app or with the organization.* Upkeep takes it away once the app is removed, and it goes with everything else 30 days after an organization ended. The test of that removal has such ids now: without this the organization could never have been removed.
- *The unique name is looked at as the statement ends* (`DEFERRABLE`). Postgres then takes no `ON CONFLICT` without a target on that table, and nothing but a helper of the tests had one.
- *The log has it* (`brought_name_changed`), for each person and without the names.

The demand on 36e stands: where the two names differ after all this, `check APP` has to stop. Whether the app was told is in the database for it now.

**Measured** in the store, in a build for tests on a loaded machine, for 10,000 people at one app. To say on the page who has another name: 0.4 s. Before, it took more than 15 s and was broken off, because behind the walls Postgres went through everybody for each of them; a test counts what is read now. To put 10,000 names right: 20 to 35 s, 500 at a time. If each waits for another's, all go in one change, 15 to 26 s, and as many ids in 14 to 36 s. Nobody of these can sign in to an app meanwhile. That many who all wait for each other is made up: it is a few in a real company.

**Tried against a real authentik,** 2026.11 and 2026.8: two people of 200 have each other's sign-in names there by the second page. The next yes put both right, and all 1,970 ids are again what authentik tells the apps that day.

**First round of the readers (hk-r12-1 and hk-r13-1, on d5600041).** Four things that were said and not so:

- *The page and the command said that an app knows everybody again by the ids alone*, while it was told somebody else's sign-in name of one of them. An app counts as right now only when nobody who is here has another name than there: whoever comes, stays behind, or is there no more. The command says `an id is kept of 4 of 4`, that the app is told another name, and not to switch it; `--json` has `told_another_sign_in_name` for each app.
- *An app of which no id is kept because of that was "nobody who comes can open it".* It is not, as soon as one person can.
- *Whoever was left out of the run, or of whom the owner did not read, and has another name here from an earlier one* was not named with it. The command goes by all who are here now.
- *Nobody gets a name of which the owner read that it stays*, also when nothing is in its way any more. That was so and no test held it. One does now.

And two more:

- *Whoever wrote their sign-in name themselves, by authentik's log, is named with it as what is known,* first and apart from those of whom nobody can say, because they are older than the log or because it does not tell what was before. The page says it wherever it named both alike: at the apps that are told one, at the names that a yes puts right, and where it is not settled yet whether an app is told one. So it holds for whoever comes for the first time too. The command names them before an app is switched, and says of no such app that it knows everybody again. An owner may say yes to it all the same: whoever is really called that has to have a way.
- *The test of somebody who opened the app through another organization* went in through the app's own. It goes through the other one now, holds that by the log, and is red when the trigger counts only its own.

**Second round (hk-r12-1, on ff2c766f).** Main is joined up to 73f8f9fb.

- *"Kim wrote this sign-in name themselves" was also said of a name that an admin had given them since,* because the log knows of a change. It is known only of the name that they have today, and only when they signed up with it, or had another right before and nobody else changed them in between: a page that is saved for the language has the name in it as well, also one that an admin gave. Of all others the page says that they may have.
- *The command now says of how many nobody can tell* whether they wrote theirs, and which page names them. `--json` has `may_have_written_sign_in_name`, a number.
- *Whoever is disabled in authentik or gone from it* stood under "Have another sign-in name there by now". They have a heading of their own, and `gone_there` in `--json`. At each app they still count in `told_another_sign_in_name`: it is told a name that cannot be looked up there any more.
- *Whom the command names as having written theirs* is held by a test now: whoever is here, also when this run left them out, and nobody who is not here.

## An app that is open to others: built

**A sign-in name stays for everybody while an app is open to others.** From the moment at which an app is opened to another organization, every id that is kept for it counts as told, and with it the sign-in name that the app is told or knows people by (0082). Both stay for everybody alike and for good, also when the app is closed to the others again. The page and the command say "was told the one here already, or can have been", for whoever it is.

- *It is written once, and not asked each time.* The paper for this put the question whether the app is open to others into each place that reads `told_at`: the page's names, the page's ids, the ids that the command keeps. There were three such places and two triggers that refuse. All of them read the one column, so the column has the answer now: when the app was first told of somebody, or can have been.
- *It goes by the app and not by the person,* also for one that was open and is closed again. That is the rule of 36e-1: no answer about somebody depends on what they did through another organization.
- *What it costs:* once an app is open to others, no name and no id that is kept for it is put right any more. Whoever wants that does it before the app is opened, and the guide says so.
- *Ids that are kept after the app is closed again* are new, and can be put right like any others until it is opened once more.
- *Whoever keeps ids holds the app whole,* so that an organization that comes at that moment is either seen or waits. Before, both could go through at once, and ids were kept for an app that was open to others.
- *From before 0082* the ids count as told where the app is open to others, or where the log says that an organization answered an offer of it or that it was closed to one. What the log no longer has nobody can say.
- With 10,000 kept ids the first opening takes 0.1 s, and each one after it 4 ms (a debug run on a busy machine, once).

**For a day after an app was closed to another organization no id is kept for it** (`app_served_others`), for nobody and whoever came from there, also when nobody did.

- *It goes by the closing alone,* which is in the owner's own log. So neither who is left out nor the refusal itself says anything of the people of the other organization, and nothing that it does makes the day longer.
- *One time is said,* on the page, by `check` (`no_ids_until`) and by the command: the last closing and a day, up to the full minute. Only where somebody has no id yet.
- *While it is open to others* the page says so too, as the command does, with no time, since nobody knows when that ends. Before this it said that everybody would find their own things.
- *An offer that was taken back before its answer holds nothing up.* The log writes it as a closing too. It is one when the last that the log has of the two before it is the offer.
- *Whoever used the app from there* is known to it by another id, and that cannot be seen, neither before the day nor after it. The refusal and the guide say to ask first.

Refusal: R41, `moving::an_app_that_was_open_to_others_tells_nobody_who_opened_it_from_there` and `moving::an_offer_that_was_taken_back_holds_no_ids_up` in the store, `an_app_that_was_open_to_others_is_not_said_to_be_ready` on the page, and `moving::that_an_app_was_opened_from_elsewhere_is_told_to_nobody_here` with the real program.

Refusal: R41, `moving::what_an_app_was_open_to_others_with_stays_for_everybody_alike` in the store, and `moving::a_sign_in_name_stays_for_everybody_once_an_app_is_open_to_others` with the real program: page, `check` and log. Each was seen red without the trigger, and the first also without the lock.

## 36d-2c, before any code

Written 2026-12-28 on top of 36d-2b. Read in the code that is there; nothing was run. It takes the place of "If the owner changes their mind the same day" where the two differ.

**The line between what can be put right and what cannot is whether an app was told.** Whoever nobody told of can be let go or put right here whole. Once an app has seen somebody by an id or a sign-in name, it keeps their things under it, and nothing here changes that. The database knows it already: a sign-in to the app that began (`app_sessions`), one that is over (`last_opened`), or an account in it (`app_accounts`). The first two are what `OpenedAlready` goes by. The third has to come to it.

### Three things that an owner can do

| What | How | For whom |
|---|---|---|
| **Take back the yes** | A button on the page of the move, until its day is over. No page and no command goes by it any more | Nobody has come by it yet, or the rest is not to come |
| **Take back the people** | On the same page, a second question with both numbers: "Take back 178 people? 2 stay: they have signed in here." By a sign-in from the last 15 minutes, as the yes. After the day the same for one person, on their page in the console and as `hallkeep person take-back`, since the page is gone by then | Whom a move made, who was never here, has no role but member, was put into no group by hand and has no account in an app |
| **Put a sign-in name right** | **By the next yes, and with no button.** The page says "Lee Hart is boss here, and lee at the old login by now. With your yes it is lee here too". If the one here is right, it is given back to them in authentik and the list read again, as now | Whoever comes by today's list, also if they have signed in here, as long as no app that is told sign-in names was told of them |

Where such an app was told already, the page says so by name, and that this app must not be switched, or not without that person's things being moved in the app itself. That is the one case that stays for good.

### Whoever stays behind, is disabled or is gone

Their name is not put right, since no owner reads a line of theirs. Whoever stays behind is settled in authentik first and then comes by the next page. Whoever left is ended here, as anybody who leaves.

### What it needs in the database (0051)

- `known_elsewhere.brought_by`, the move that brought them. Its row goes after a day, so there is no foreign key. It is empty for whoever came before 0051, and they are taken back one by one.
- `known_elsewhere.let_go_at`. The row stays, so that the next page can say "was taken back on 3 January", and an owner who removed somebody on purpose does not bring them again by a yes to 200 names: they are a list of their own, marked "Look at this before you say yes".
- The id there and the sign-in name are one person's only among rows that were not let go. Two people who swapped names have to be put right in one statement, so the two `UNIQUE` become constraints that are looked at when the statement ends, for the rows that count (`EXCLUDE ... WHERE (let_go_at IS NULL) DEFERRABLE`). To try first: that an index of that kind is as fast for 10,000 people, and that nothing names the old ones in an `ON CONFLICT`. In `moving.rs` nothing does.
- `name_there` may change, and a row of `app_person_ids` may go, while the app was not told of that person. Two triggers hold that and not the program alone. Today both refuse always.
- Whoever is brought again after they were taken back is **a new person with a new membership.** The old one stays ended, as the log has it. So `LeftHere` must not see an address of somebody who was let go, or nobody could come back.

### What happens to whoever is taken back

The membership ends by the same way as any other, with its line in the log and its report. Their password and digits go, and the ids that were kept for them. No letter is sent: they have never heard of this login. Their address was never shown to be theirs, so nothing of that is to be let go.

### Refusals to write first

1. Whoever has signed in, or got in by a letter, a moment before is not taken back. The person is held as they are when they are brought.
2. Whoever was a member before the move is never taken back by it.
3. No name and no id changes at an app that was told of them: by a sign-in, by one that is over, by an account.
4. The last owner who can get in is not taken back.
5. By no yes from before: whoever was taken back does not come by the same command with the old id of the move.
6. An owner of another organization, an admin and an agent get the same answer as for a page that is not there.
7. Nobody gets the name or the id of somebody who was not let go, also when two swap and a third takes one of theirs.

### In which order, and how large

| Part | Lines without tests |
|---|---|
| 0051, letting go and putting a name right in the store, with the two triggers | 300 |
| The name by the next yes: page, `bring`, and `keep_app_person_ids` for whoever has another by now. The page has the number 4 | 200 |
| Taking back: the page, the console, `person take-back`, the log | 350 |

With 850 it is more than the 600 that were guessed. The name comes first, since the page sends owners to it today, and it can be merged by itself. Taking back can follow.

### For the lead

- *Putting a name right by the next yes, without a button,* is what I would do. The other way is a button for each person, which 200 names make a day's work.
- *The ids go with the person,* which differs from what was written before ("only with the app"): then the app had to go and come again. As no app was told, nothing is lost by it.

## 36d-3, who has not come: built

2026-12-28, on top of 36d-2c (branch `36d-3`, migration 0070). As on the paper below, but for this:

- *The routes are `/not-come`, `/not-come/counts` and `/not-come/letters`,* and not `GET /people?not_come=true`: each line has more than the list of people has, and what it costs is paid only by who asks for it. `needs_letter` gives those who get in by a letter alone, or the others.
- *The letters count toward the daily limit.* The paper said that a recovery does not count today. That is wrong: a recovery that was started has always counted for whoever is invited after it, but no recovery is held up by it. These are. The page says before the press how many can still go today, and what happens with the rest.
- *"Has come" is whoever signed in anywhere in this Hallkeep since the move.* They go off the list, and get no letter, without a word on where. A test has somebody who belongs to two organizations.
- *Each letter is judged as it is pressed and once more as it goes out.* Whoever came, left or got a role since they were marked gets none, and is named with why. So is whoever has one on its way, or got five today.
- *Two people who press at once, at two copies of the program, send no more than one could:* a change holds the organization, and the second sees the letters of the first.
- *No agent sends them,* whatever its role, and it does not wait for a yes either: `for_people`, with what it can do for one person.
- *The day on which a password ends* is read behind a wall of its own (0070), by the organization alone whose move made the person, and only while they have not come. Never the hash. A password that is past its day and still there is an owner's. It is not in the list as one that counts, because that would say of the other owners what only owners may know; owners read it above the list.
- *Whoever comes for the first time and had nothing here* is no longer asked what should happen with how they signed in before, on the page of the link. The letter that follows says "You can sign in now" and not "You are back in". Whoever came with a password is still asked, since that is from before.

**Measured** in the store, in a build for tests on a loaded machine, with 10,000 people who have not come: the numbers 0.07 to 0.11 s, a page of 100 of the list 0.08 to 0.34 s, 100 letters written down 1.7 s.

**Not done:** the list cannot be searched in the console, only by the API. The page loads 100 of each kind at a time.

**First round of the readers** (hk-r11-1 and hk-r10b-2, on c0baa974)

- *The page claimed that a letter had arrived,* also when the program knew that it could not send it, and what it told an admin to do sent nothing. It says now that one was written, that nobody here sees whether it came, and to stop it and send another. A test does just that. It does not say "could not be sent": the program tries only where an address was shown, so that would tell whether one was (R43).
- *After the first hundred* the next ones come by "Show the next 100", and the sending says so when nobody is left to mark. Before the press it says that these letters are not there for invitations that day.
- *Whether there was something before is judged once more as the new way in is kept,* under the lock of the person. Where there is something by then, nothing is kept, the link works on, and the page asks.
- *A page from before somebody came* says that there is a question by now and has the way to it. Its script stopped without a word before.
- **Not built as asked: that somebody is disabled is not said.** The reader wanted it in the list, for several and for one. An organization is not told that somebody is disabled in the whole installation: `core/src/access.rs` says so of who can open an app, and a test there holds it. This would have been the one place that tells. So the answers are the same for everybody, and a test compares them. They say that such a person gets no letter, that this is not told here, and that whoever runs Hallkeep knows. If it is to be told, that rule is to be changed first, for every place.

## 36e and 36d-4, before any code

Written 2026-12-29. Read in the code that is there; nothing was run.

**What is left of 36 is the switch.** People, groups, access, passwords, digits and ids come over, and a test has 200 people and 14 apps of a real authentik. But no real app was switched yet.

**36e-1, `check APP` says whether to switch.** For each person who can open the app, the command sends what authentik tells it of them today, the id and the sign-in name. It hears one of four things back: the same is kept, another one is kept, none is kept, or the app was told already. Any difference that would make a second app account ends in "Do not switch this app", with the names, what to do, and an exit code other than 0, since the guide has it right before the step. (Today `check` always ends with 0.) The route takes the right to manage the app, in the organization that the app is of. It gives out no id, and whoever guesses learns only what the app would tell them. About 500 lines, no migration, two readers: who learns what, and whether it ever says yes wrongly.

**36e-2, the ten apps of `scripts/try-app`, there and back.** For each: somebody signs in through authentik and leaves something in the app; the switch goes by the guide alone; they find it again and the app has as many app accounts as before; then back. The guide gets a table of what each app needs. Of Vaultwarden we know that it refuses them until its own table is changed; of the other nine nothing. An app that cannot be switched without touching its database is named as that, and is no failure of 36. One builder, and then somebody who has only the guide. About 400 lines, nearly all tests.

**36d-4, brought and turned off, after both.** Whoever is locked or disabled there comes with their ids and does not get in until an admin says so. It needs a mark on the membership, which every place that asks who gets in has to read: sign-in, apps, recovery, keys, the letters of 36d-3. An organization sees its own mark, unlike `people.disabled_at`. 600 lines, a migration, two readers. **Without it nobody is lost:** they stay behind, are named, and a later run brings them with their ids for as long as authentik is there. So 36 can be done without it, and it is worth building when somebody has to turn authentik off with people still locked in it.

**Apps with SAML stay out of 36.** The reading leaves them behind (`Why::Saml`), and no id of theirs is kept (`WhyNoIds::Saml`). 32 has what they would need by now, so it is a ticket of its own. The guide says it before anybody begins.

**For the lead:** the exit code of `check APP`, whether 36 is done without 36d-4, and SAML as its own ticket. Built so if nothing is said: other than 0, yes, and yes.

## 36d-3, before any code

Written 2026-12-28 on top of 36d-2c. Read in the code that is there; nothing was run.

**What it does.** An admin sees who was brought and has not come, and writes to those who need a letter.

- **The list.** "Has not come yet" becomes a choice in the list of people, beside those who left. It has whoever a move made, who belongs here and never signed in (`known_elsewhere.came_at`). Each line says how they can come: with their password from there until a day, or only by a letter, and whether one is under way. The API has the same (`GET /people?not_come=true`), so an agent that may read can say it too.
- **The console's home** has one line with the number and the way there, from 30 days before the first password ends. That is day 60 with the usual 90. "Day 60" itself would come too late for whoever set 45 days. Whoever comes by letter alone counts from day 60 after they were brought.
- **Letters to several.** Whoever may start a recovery marks people in that list, 100 at most at once, and one press sends each the letter that they could be sent one by one today. Those without a password that still counts are marked first. Whoever has a role inside Hallkeep cannot be marked, since a letter alone brings none of them in for days. Each letter is judged by itself and has its own entry in the log, and the answer names whoever got none, with the reason. Nobody is written to unasked.
- **Owners whose password stays past its days,** as the page of a move names them (`owners_who_wait`), stand over the list with what ends that: another owner signs in, or says that their address is theirs. Only owners see it, since it says that no other owner counts yet.

**What it needs of 36d-2c: nothing in the database.** `came_at`, the end of a password and the letter of seven days are on main since 31. Taking people back is not built, so the list has no button for it and says that whoever was brought by mistake is ended as anybody else. If it is built one day, this list is its place.

**What it needs beside that**

- **A small migration.** The day on which a password ends stands behind the walls of the person, and no organization can read it. A policy shows it to the organization whose move made them, for as long as they have not come. It never shows the hash, and nothing at all once they came: from then on their password is theirs. The first refusals to test are these two, and that another organization to which they belong reads nothing.
- **The daily limit for letters.** A recovery does not count toward it today, because nobody is to wait who cannot get in. These would count: nobody waits at the door for them, and without it an admin's stolen session could write to a whole company at once.
- An agent asks for a yes for each recovery today. Letters to several are for people alone, in the console, in the first version.

**Size:** about 850 lines without tests: the store 200, the API 200, the console 400, words and the guide 50. Two readers, for the letters and the walls. The guess before was 800.

**For the lead:** the number of the migration, and whether these letters count toward the daily limit (built so if nothing is said).
