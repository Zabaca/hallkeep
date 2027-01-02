# 33. Provisioning: apps that make and close their own accounts

**Outcome:** giving someone access makes their account in the app, and taking it away closes it, without anyone's existing account being touched by surprise.

**Read:** RFC 7643 and 7644; `docs/research/proving-it.md` section 3; 11's jobs.

**Owns:** `crates/scim`, its modules in `store`, `api` and `console`.

## The shape (2026-12-27, against 32c and `26c-console` as they are on main)

Built are the protocol (33a) and what is kept (33b), and nothing uses either yet. The Results below say what each step means and what is there. `26c-approvals` is not on main yet: where a no can have a reason by then, it has one here too.

**One idea carries it.** No job says what to do. It says of whom to look, and what should be is read when it runs. So a job that is late, doubled or out of order does no harm, and one that was lost is found again by the next look.

### What runs when

| Work | Begun by | Does |
|---|---|---|
| **Find** (one for an app) | whatever changes who can open it: access, a group, a membership that ends, the yes to the preview; the address becoming theirs to tell (`say_theirs`); once each hour | holds who can open the app against `app_accounts`, by one statement, and queues **settle** for whoever differs. A group of 5,000 is one job and not 5,000 in the transaction of an admin, as `end_sign_ins_to_app` is |
| **Settle** (one for a person and an app) | find; a changed name or address of that person | reads how it should be and `Everybody`, then `look_up`, `beside`, `take`. A step that `waits_for_a_person` is written down and not taken |
| **Read** (one for an app) | a person who asks for a preview; each night | reads the whole list, `ask_for`, `preview`, and keeps it. At night nothing is done with it but showing the differences, unless putting them right is switched on |

- **A change while its own job runs must not be lost.** The same work does not wait twice, and a job under way still counts as waiting. So each change adds one to `wanted` in `app_accounts`, and settle ends only when that is still what it read at its start. Otherwise it goes round again.
- **Closing goes before making** within one app. An app that takes little lets somebody wait for an account, and nobody stay in.
- **Tried again** as jobs are today, and as long as the app says (`Fault::again`). `StillOpen` and `NotSure` too. After a day it is given up and told on Home, with a button that begins anew.
- **`TokenRefused` stops the connection and not the person:** one line on Home, no more requests until there is another token, then find.
- **Reading a list can take longer than the two minutes for which a job is one copy's.** The runner holds on to such a job while it works, for ten minutes at most, and then says that the app is too slow to be connected.

### Tables

All of them belong to the organization that has the app, with the walls that 0033 has.

| Table | One row for | Holds |
|---|---|---|
| `provisioning` | an app | address, token (sealed for this row), `Ways`, what closing is, whether it is being set up, on or stopped and why, whether nights put right |
| `app_accounts` | a member and an app. It outlasts the membership, as `saml_person_ids` does | the app's id, `known_as` (every address that the app was told for them, written before it is told, and every address and user name that stood in the account when a person said yes to it; nothing else), the id from elsewhere that a person said yes to, `wanted`, what was read last and when, the step that waits, whether **a making ended unsure** |
| `provisioning_previews` | a preview | its print, who asked, when, how many of each kind, what is missing in the list |
| `provisioning_steps` | a person or an unknown account in a preview | the step, the yes to it, what came of it. By rows, since a list can have 20,000 |

- **`app_accounts` has a unique index on the app and its id. It must never be dropped:** at an app that gives ids out again, it alone keeps a leaver's step off the account of the next one. Whoever takes an account over takes the id from whoever had it, in the same transaction.
- **A preview shows people whom Hallkeep does not know.** It is removed after a week, and the log has numbers and not names of them.

### What a preview shows

1. **Whether it can be connected at all,** and if not, why in a sentence: the token, the address, an app that is too slow, and the two below.
2. **Numbers first:** 41 have an account already, 3 are made, 2 are changed, 1 is closed, 6 wait for you one by one, 12 are there and not known here.
3. **Then each by name,** the ones that wait on top. For each account both sides beside each other: who it is here, who it is there.
4. **Whoever gets none:** people whose address may not be told yet, and what they do about it. They are never taken for somebody who should have none.
5. **What is missing:** how many the app counts and does not show, and who is unclear because of it.

The yes is to its print. It is refused when the settings or who can open the app changed since, or after an hour. What changed at the app since is found by each step for itself, which then waits.

| At the app | What it means | What the page says |
|---|---|---|
| It answers 400 or 404 past its last page | the end of the list, when as many were seen as it says | nothing, when as many were seen as it says: that error is the end of the list. Otherwise: "The app stopped in the middle of its list" and what it answered |
| It counts one more than it shows | everybody new is `LeftOut` for good, and nobody is made. Safe | "The app says it has 42 accounts and shows 41. Until it shows all, nobody new gets one, since they may have one already" |

### Whom a step is held against

- **`Everybody` is every member and every invited person of the organization,** not only those of this app: an address in the account may be Kim's, who does not use this app. Each has the address that the organization shows of them, or that the invitation was written to. Whoever has left is among them for as long as an account is known as theirs. Only the store can make one, for one organization, one app and one moment, so nobody can be left out by mistake. The preview, `App::look_up`, `App::beside` and `App::take_over` all take it.
- **Leavers in a preview are the same ones:** those whose account is known. `App::take_over` alone passes over whoever has left, since their id gives way to a yes.
- **It is asked once more right before `take`,** with an `Everybody` that is read then. This is no doubled work, although the print of a preview covers whom it names: time passes between the yes and the doing, and somebody can have come or taken an address since. When it names somebody whom the yes did not name, the yes is void, and a person is asked anew.
- **After `Different`, a preview goes on with `look_up` for that one person,** and never with its list. A list can say less than the account does, for example without `emails`, and would say the same for ever.
- **To try, and to settle, in 33d:** Robin left, and the account under the id that we kept has an id from elsewhere and Kim's address. Both get `SeveralPeople`, so Kim is never offered to take it over while Robin's kept id stands there. The page needs a way out of it for a person: that the account is no longer Robin's, which takes the kept id out. **The same way out for `SomebodyElses`:** sales@ and its account went from Robin to Kim. Kim gets `SomebodyElses(Robin)` as long as Robin's kept id or our id for Robin stands there, and the only yes on offer closes or writes over the account that Kim uses. So the page offers "this is Kim's now" there as well.
- **That way out also leaves Robin out of the others for this one account,** beside taking the kept id out. Without it `take_over` for Kim is `Different` for ever where Robin still works here, since our id in the account still names Robin. It is a yes of a person who read both names, for this one account, and it is in the log.
- **Opening again, in 33d:** at an app that frees the address of a closed account (`closed_holds_address: false`), a closed one that was once Robin's, with another system's id in it, can carry Kim's address. Kim is not found there, and `take_over` opens it again as Robin's. `AppAccount::strange_to` gives the address and not whose it is, so the page puts Kim's name beside it before the yes, as every other step does.
- **Two accounts of one person, in 33f:** one is ours and the second is another system's (`SeveralAccounts`). When they leave, the first is closed and `take` says that it is done. The second stays open, and is seen only among those not known here. The report remembers that there were two, and says the second one.

### What waits for a person

| What | Who can say yes |
|---|---|
| The first preview, as a whole | whoever may manage the app, signed in within 15 minutes. An agent's request waits, always |
| A match by address after that; an account that no longer says it is theirs | the same, for that account. A list of them at once shows each on both sides |
| An account with another id: of another login system, or **of somebody who has left here** | the same, by name or by such a list. Then `App::take_over`; where the app never takes our id later, the yes is kept with the id that stands there (Result of 33a) |
| **An address in the account that is not known as theirs**, before a change, opening again, deleting, and closing without our id in it | a person who reads the address, and the name of whoever shows it here. One yes settles it |
| Another address for the connection, also at the same host; closing by deleting; nights that put right; how the app keeps ids | a person, when an agent asks. A new token for the same address does not wait |
| Several accounts, or several people, for one | nobody here: the page says what to put right in the app, and looks again |

An agent never says whose an account is, also not where an organization lets agents do everything at once. That is 32c's rule for ids from elsewhere, and the same reason, `changes_who_is_who`.

### When somebody leaves

The report has one of these for each app, and "closed" only where it was read afterwards: *closed at 14:03*, *being closed*, *waits for a person* (with the link), *could not be made sure of* (`NoLongerFits`, `NotSure`, `StillOpen` after a day), *by hand*, *has none that is known*.

**Which accounts still wait stands first,** before everything that is done: each is open until somebody says yes. An account that was closed with an address in it that is not known as theirs says so beside it.

**A making that ended unsure is remembered and told.** The account can be made and the answer lost, or be made late. When the person leaves before the next try, `look_up` says `Nothing`, and the account stays open. So the mark is written before the request goes out, at every kind of app, and taken away only when the account is known or was seen not to be there by a look ten minutes later. At an app that keeps no id of ours, whoever leaves with it is *could not be made sure of*, with the address to look for in the app.

### Decided here

- **At first only for members of the organization that has the app.** For an app that is open to others, the page says that their people get no account by this. It comes with 42.
- **Turning an app off closes nobody's account.** It can be for an hour. The page and the answer say how many accounts stay open there, and offer to close them first, as a step of its own.
- **Whoever leaves while an app is turned off** is closed there all the same, or told as *by hand*. An app that is off is never passed over in silence.
- **Removing the connection or the app closes nobody either.** The page and the answer say how many accounts stay open there, and offer to close them first. What was known of them goes with it, and nothing here can close them after that, so removing asks for that once in words.
- **The address told is the one that OpenID Connect and SAML tell,** by the one function (below). When it changes, somebody can sign in before the app was told, and an app that makes accounts by itself then has two. The next night shows that; nothing prevents it. For the first version, that it is shown is enough.

### In parts

Lines are without tests, and guesses by what 32 took. The tables come in one migration, 0045.

| Part | What | Owns | Lines |
|---|---|---|---|
| **33b Kept** | the tables, the connection, the unique index, events with their risk, `Outgoing` as a `Sends`, in the crate the end of a list by an error and the kept yes for an app that never takes our id | `provisioning.rs` in `core` and `store` | 1,400 |
| **33c Running** | find and settle, `wanted`, the unsure mark, the held job | `provisioning.rs` in `hallkeep` | 900 |
| **33d Preview** | read, the yes, steps that wait, the night | the same, beside it | 1,000 |
| **33e Setting up** | API, command, files and plans at once | `provisioning.rs` in `api`, `cli`; `config` | 1,300 |
| **33f Leaving and Home** | the words in the report, the lines on Home | `departures.rs`, `home.rs` | 400 |
| **33g Console** | connecting, the preview, what waits | `console/src/apps/provisioning` | 1,200 |

33b first, alone, with two reviewers. 33c and 33d after it, in that order. 33e to 33g side by side. **Nothing can make a connection before 33e**, so what is on main until then reaches no app.

**Shown by:** each job stopped after each request, over two copies; a change in the middle of its own job; 5,000 people in one group; a leaver at each of the six words above, held against what the stand-in really has; an id that was given out again, with the index and, to see the test fail, without it.

## 33d on paper (2026-12-28, agreed with the lead's limits, which are in it)

**What it does.** A preview is read, kept and shown. A person says yes to it as a whole, or to one account. The jobs of 33c do what was agreed.

- **Read** is a job that is held on to. It reads the list, asks for known accounts that the list leaves out, and keeps the preview with its steps, whoever waits on top. If it cannot, the connection stops and says why.
- **A yes does nothing at the app.** It writes what was agreed beside each person's account and begins a look. Settle does a step that waits only when the account is still as it was agreed, and nobody is named whom the yes did not name. Else it waits anew. So there is one way of doing things, and it is the one that was stopped at each request in 33c.
- **A yes counts for a day.** The preview itself can be agreed to for an hour. Any change to the connection takes away the ones that nobody agreed to.
- **No migration.** The agreed step goes where the waiting one is (`waits`), which is JSON.

**Owns.** New: `previews.rs` in the store and in `core/provisioning`, `reading.rs` in `hallkeep/provisioning`. Changed: `settling.rs` and `provisioning.rs` of 33c, events and risks in `core`, and in the crate: `SeveralPeople` and `SomebodyElses` name the account too, `take_over` can leave one person out, and a list can be shared.

**What people meet.**

1. **The first yes covers** whoever is made, changed or closed, and a match by address when every address in the account is theirs. **Not covered,** and said yes to by name: a strange address, an id from elsewhere, an account that is somebody else's. Those hold up nobody else. **Nor is an account covered that would be deleted:** where closing is deleting, those are agreed to apart, with their number and names. Turning off is covered. The page says how many accounts there are nobody's here, and that Hallkeep never touches them.
2. **Up to 100 of the same kind can be agreed to at once,** each shown on both sides, for an id from elsewhere and for a strange address that nobody here has. Who comes from another login system has an id from there in every account, and 500 single yeses would not be read. **An account with an address of somebody else here is agreed to one at a time, always.**
3. **"This is Kim's now"** takes the account from Robin. It names both, is in the log, is never an agent's to say, and takes a sign-in of the last 15 minutes by whoever may set up the connection. If Robin still works here and can open the app, Robin gets a new account. The page says that before the yes, and what Robin loses.
4. **An agent may ask for a preview** and gets the numbers and the people here. Accounts that are nobody's here it gets as a number only. Its yes to a whole preview waits for a person, always.
5. **Once a day** the list is compared, between 0 and 6 UTC, at an hour that differs by app. The last one is kept. It changes nothing unless putting right is switched on, and then only what waits for nobody. That is off until somebody turns it on.
6. **At an app that cannot be asked for an address,** those who are made share one list, ten minutes old at most. Today each reads all of it twice: for 5,000 people that is 10,000 lists. Whoever was tried before gets a fresh one. An account that somebody makes by hand in those ten minutes can be doubled, if the app allows one address twice. So when a run is done, the list is read once more, and names it the same day.

**Size.** The table above guesses 1,000 lines, and 33c took 1,500 where it said 900. I expect about 1,650, so it is cut:

| Part | What | Lines |
|---|---|---|
| **33d-1** | read, keep and show; the yes to the whole; settle by a yes; the shared list | 1,000 |
| **33d-2** | the yes to one and to many, "this is Kim's now" | 650 |
| **33d-3** | the limit on deletions in a day, why an app refused one, the daily look | 700 |

33d-1 can go to main alone, since nothing connects before 33e. 33e can begin on it, and goes in after 33d-3.

**To show, tests first:** a yes to a preview that is an hour old, of another connection, or after somebody came or went; an account that changed between the yes and the doing; a yes stopped at each request; an agent's yes; Robin and Kim at apps that take, keep and never take our id; 20,000 accounts.

**Not known:** how long 5,000 first accounts take at a real app. At 0.3 seconds for a request, about four for each person and four people at once, it is 25 minutes.

## 33g on paper (2026-12-28, agreed with the lead)

One section on the app's page, **"Accounts in Notion"**, after "Who can use it", for whoever may manage the app. Whoever only opens apps sees nothing of it. No new page and no new area: 33f's lines on Home lead here. The screen says "account in Notion" or "Kim's Notion account", never "account" alone. SCIM is named once, as help for whoever looks for it in the app's settings.

### Connecting

1. **Before:** "Hallkeep can make an account in Notion for whoever may open it here, and close it when they may not. Nothing happens in Notion before you have seen it and said yes." One button, "Set it up".
2. **Two fields,** "Address" and "Token". Help: "Notion calls this SCIM, or user provisioning. It gives you both there." Above them, what the app's template knows (below). The token is never shown again.
3. **"Try it and keep it."** It is asked before anything is kept. A refusal stands at the field, with what to do: the token is refused, it may not look after accounts, the address redirects or speaks something else. Kept, the list is read at once.
4. **Reading:** "Reading Notion's accounts, since 14:02. You can leave this page." When the app does not answer: "Notion has not answered. It is tried again. Nothing was changed."

### The preview

Numbers first, each a line that opens. Only lines with a number are there, in this order:

| Line | Opens to |
|---|---|
| **6 need your word, one by one** (in the colour of what waits) | said here, answered after the first yes |
| 3 get a new account | name and address as Notion will be told them |
| 41 have one already | here and in Notion side by side; "nothing changes", or what changes, old and new |
| 1 account is closed | who, and why |
| 1 account would be deleted for good | names, and a yes of its own |
| 12 accounts in Notion are not known here | listed. "Hallkeep never touches them." |
| 2 have yet to show their address | none is made for them, one that they have stays as it was, and how they show it |
| Notion counts 42 accounts and shows 41 | "Until it shows all, nobody new gets one." |

- **One button: "Yes, look after these accounts".** Where it closes accounts, a tick first: "1 person loses their account in Notion". Deleting is never in it: after the first yes, "Delete 1 account for good" with the names.
- "Read at 14:02. You can say yes until 15:02." After that, or when the page is refused (`preview_outdated`), "Read again". Whoever signed in more than 15 minutes ago is asked to sign in first, as elsewhere.
- **After the yes:** "Hallkeep looks after 44 accounts in Notion. 3 are being made." The number goes down as they are done.

### What waits for a person

One question at a time, the oldest first: "1 of 6". Each shows both sides before any button: **here** (name, address) and **in Notion** (name, user name, addresses, its id where two would look the same). An address that is not known as theirs is marked, with "not known as Kim's". There is no "no": whoever will not say yes reads how to put it right in Notion, or takes "Next question", and it goes on waiting.

| Waits because | The question | The button |
|---|---|---|
| It has Kim's address, or a strange one too | "Is this Kim's account in Notion?" | "Yes, it is Kim's" |
| It was set up by another login system | "Another system looks after this account. Is it Kim's?" | "Yes, it is Kim's, look after it here" |
| Its id is of somebody who has left | "This was Robin's account. Is it Kim's now?" | "Yes, it is Kim's now" |
| It is known as Robin's, who is here | "Is this Kim's account now?" with what Robin loses, and whether Robin gets a new one | "Yes, take it from Robin" |
| Kim lost the app | "Close Kim's account in Notion?" with what took the app, who did it and when | "Yes, close it" |
| The same, and closing is deleting | "Delete Kim's account for good? Nothing brings it back." and why it waits (the app refused, or many at once) | "Yes, delete it" |
| Several accounts, or several people | what is wrong, and "Put this right in Notion" | "Look again" |
| Kim has no first and last name | "Notion needs both." | a link to Kim |

**Who may say it** is shown by the question, as 198's round decided: it takes a role that reaches everybody whom it names. Whoever may not reads in the button's place: "Only an owner can say this, since it is about Ada's account. Owners: Sam Li, Robin Vega." No button that would be refused. A question that changed meanwhile (`question_outdated`) is read anew, and says so.

**Many alike:** under the question, "27 more are like this one." They open as a table, both sides on each row, none ticked, with "Tick all", and "Yes to these 27". Only those that name nobody else, up to 100 at once.

### With 3 people and with 3,000

| | 3 | 3,000 |
|---|---|---|
| Preview | every line is open, names under it, no second page | closed lines with numbers; each opens 50 and "Show more" |
| The yes | "Yes, look after these 3 accounts" | says what it does: "Yes: make 2,900, keep 97, close 3" |
| Questions | one at a time, no table | one at a time, and the tables of those alike |
| Deletions | the names | the number, the names by pages, and "more than 10 in a day wait for your word" (fewer in a small app) |

### When something is wrong, and at night

- **The app does not answer:** "Notion has not answered since 13:00. What is to be done is done when it answers." Questions can still be answered.
- **Stopped:** the reason in one sentence, "Nothing is asked of Notion until this is put right", and the field to do it with ("Give a new token").
- **A new token, accounts known:** nothing is written until one of them is found there. Said so.
- **The night's look found something:** "Last night 3 accounts were not as they should be: 2 are missing, 1 was closed in Notion." With "Read again" (a yes needs a fresh list). Where putting right is on, the same without the button.
- **Turning the app off, removing the connection or the app:** where the page asks already, it says "44 accounts stay open in Notion. Nothing here closes them after this."

### Advanced, closed

The address and a new token; what closing is (turning off, or deleting with its warning); "Put right each night what differs", off; how this app differs (the `Ways`, each as a yes-or-no question, all as usual); "Stop looking after accounts here", which asks once, in words, for what stays open.

### What the picker's templates know

`provisioning` in the 28 files: whether the app has SCIM (11 yes, Tailscale no, 16 unknown), what it needs (a plan, mostly) and its habits (AWS: tokens last a year; Slack: nobody can be deleted; Grafana: only with SAML). **None says how the app differs (`Ways`).** That comes with whoever connects a real one, as 33a says.

- With the app's template known, the form shows `needs` and `habits` above the fields, says "Nothing here tells whether this app can" for unknown, and offers no form where it is "no".
- **An app does not remember its template** (the gap noted under 35c). Without that the page shows none of this. **To decide:** apps keep the template's name (one column, a migration number from the lead), filled when one is made by it; apps that are there have none. My word: do it, in 33g-1.

### What it needs of the API (sent to hk-b12, 33e-1 is his)

State, counts (waiting per answer, being done), since when the app has not answered, and the daily limit of deletions; a try that answers with a fault on the field; lines and questions shaped by the API, not `scim`'s JSON; for each question `may_answer`, the role it needs and who has it; questions filtered by answer; preview lines addressable by kind.

### In parts

| Part | What | Lines, without tests |
|---|---|---|
| **33g-1** | the section, connecting, reading, the preview and its yes, stopped | 1,200 |
| **33g-2** | the questions, those alike, who may say it, deleting | 1,000 |
| **33g-3** | the night, Advanced, what turning off and removing say | 600 |

Each after the API that it needs. 33g-1 can go in before 33g-2 only if the preview says where the questions are answered until then (the command, when 33e has it). **Tests first:** an admin at an owner's account sees no button; a preview that ran out; a token that is refused is at its field; nothing of the token is in the page afterwards; 3,000 by a stand-in; the whole by keyboard at 360 px.

## Build

- **Look up, preview, then act.** The first connection reads what the app has and shows: matched by address, to be made, there but not known here. Nothing is sent before a person or an approved agent says yes. What is not known here is never changed or closed, only listed.
- **After that** each change of access, name, address or group is a job; one person's jobs run in order; tried again with growing delays and as long as the app says to wait; after a day it is given up, shown on Home, and can be run again.
- **A match by address alone, after the first yes, waits for a person** (from the shape of 33a): one that came into the app after the preview, or that another system looks after, would else be taken over by a job that nobody looked at. Everything known by the app's id or by ours goes on by itself.
- **Closing** is `active: false`. Nothing is ever deleted unless the app's settings say so, by name and with a warning.
- **How apps differ is data,** not branches in the code: `externalId` needed, PUT erases what is left out, no groups, one filter for each request, no deletion.
- **Every night** the app's list is compared with ours and differences are shown; they are not put right by themselves unless that is switched on.
- The token is sealed, tested before it is saved, and never shown again.

## Done when

The same set of cases runs against a strict server written by others and against stand-ins that behave as Slack, GitHub and an app that breaks half way. A program stopped at any point of a job leaves no second account (tested by stopping it at each). A preview that is out of date is refused.

## 33a, ahead of 31: the protocol alone

**Outcome:** `crates/scim` can look up, preview, make, change and close accounts in an app over SCIM 2.0, proven against a strict server of others and against stand-ins of what real apps do. Nothing in Hallkeep uses it yet, as with 32a.

**Owns:** `crates/scim`, `scripts/test-scim`, its job in CI. No table, no route, no page.

- **Pure where it can be.** What the app has and what should be there go in, a preview comes out: *matched* by address, *to be made*, *to be changed* (which fields, from what to what), *to be closed*, *there and not known here*. The last is never touched. Two accounts there with one address, or one there that two people here would match, are said and stop those people alone.
- **A preview has a print** of what it was worked out from. Acting on it reads what it changes once more, and stops for whoever is different by then.
- **How an app differs is data** (`Ways`): `externalId` needed, PUT erases what is left out or PATCH is taken, no groups, one filter for each request, whether a closed account still holds its address, what "closed" is. No app's name in the code. The data has room in the app templates (35), whose schema is not changed yet.
- **Closing is `active: false`.** Deleting is a way of its own that somebody must have named, never what a failure falls back to.
- **Stopped at any point leaves no second account:** look up before making, by `externalId` first and by address after; an answer that was lost is looked up and not sent again. Shown by stopping it after each request.
- **Said back in kinds, not in the app's words:** wait this long (`Retry-After`), try again, it will never work and what to do, the token is refused. What an app sends is cut and cleaned before it is kept, and the token is in no error, log or `Debug`.
- **Sending is a trait.** The program's one client for what goes out (`crates/hallkeep/src/outgoing.rs`) fits it; the crate opens no connection itself.
- Sizes and pages of a list have limits, and an app that never ends its list is stopped.

**Done when** the same cases run against `scim2-server` (pinned, in a container) and stand-ins that behave as `docs/research/proving-it.md` section 3 says of Slack and GitHub, and one that breaks half way; the reading of answers is fuzzed as `saml`'s is; `cargo deny` passes. What a real app does differently from its papers cannot be known here, and the Result says so.

## Result of 33a

Built 2026-12-27: `crates/scim`, with nothing that calls it yet. The crate's own page (`src/lib.rs`) says in what order it is used.

**Three rules, which 33 builds on**

1. **An app's answer to a write is a claim. What a person is told is what was read afterwards.** After making, changing and closing, the account is read once more by its id. A 404 is "gone" only when it is an answer in SCIM's form and the list or a look-up does not have the account either. What cannot be shown to be so is `NotSure`, and is never called closed.
2. **Whose an account is is asked directly before each write and each taking over,** whatever was found earlier, by one function (`matching::whose`). Where the app keeps our id: ours, whatever its capitals; none, which needs a person's yes; or another one, which is `Unclear` and touched only by a person's yes to that account. The app's id that we kept is only where to look. Where the app never takes our id, it counts for as long as the account still fits the person. "Made" is an account with our id. An app that keeps none has to answer 201, name the account, and have the person's address in it; otherwise it is a match by address and asks.
3. **A list is whole only when a page brought nobody new and as many different accounts were seen as the app says there are.** What is missing is counted. An account that we know and that the list leaves out is asked for by itself (`App::ask_for`) and said (`Preview::left_out`). Whoever may be among the missing ones is `Unclear`, not "nothing to do".

**What the rest of 33 has to know**

| | |
|---|---|
| **A step that waits for a person** | `Step::waits_for_a_person`. The crate does nothing about it: whoever takes steps by itself asks first. It waits when nothing in the account says that it is theirs (only an address leads to it, or the id that we kept and that no longer counts), and when the account has an address that is not known as theirs (next row). What the yes is good for afterwards is in the table below. A match that asks for no change can wait too: to keep its id is to take the account over |
| **An address that is not known as Robin's** | Known are every address that the app was told for Robin, and every one that stood in the account when a person said yes to it (`Person::known_as`). Nothing else, **and none that somebody else here shows by now,** unless it is the one that Robin is to have: sales@ goes from who leaves to who comes after, and so does the account. It is seen by what is given `Everybody`. Any other in the account is a `StrangeAddress`, and the step has it, whatever id is in the account. **What writes over something waits for it:** a change, opening again, taking over. **Deleting waits too. Closing** goes on where our id is in the account, and waits where it is not. Another name, another user name that is no address, or other capitals do not matter. One yes settles it for good, also where an app writes addresses in a form of its own. Only for one that somebody else shows it is asked each time, as long as it stays in the account. **An account with no address at all** has its user name in that place, or else its name, unless one of the two is Robin's; what somebody who left is called is not kept, so there the user name alone counts. **What the app sends as no text** (an object, a list, an entry without `value`) is shown as the app wrote it, and is not known as anybody's |
| **What is said of such an address** | The address as the app has it, and "is not known as Robin's". Kim is named (`StrangeAddress::of`) only when it is the one that Kim shows to this organization, or that the organization wrote in the invitation, which is what `Profile::address` is. In every other case the words are the same, and nothing says that Hallkeep knows it from elsewhere. A closing that goes on says them in the report as well |
| **Both ways of looking say the same** | `App::preview` of all, and `App::look_up` for one, and both name the same people, since 33b: one function holds what was found against `Everybody`. One thing is left to the next preview: where the app cannot be asked for an id or an address, a second account beside a known one that has it is not looked for, as long as the step waits for nobody. That would take the whole list for each change of a person |
| **An app that never takes our id later** (`KeptAsMade`, `NotKept`) | The first yes to an account counts for good, for these apps alone, while the app's id belongs to that one membership and the account still fits the person: it has an address or the user name that is known as theirs. Keep in `known_as` what stood in the account that they said yes to, and add what the app is told, before it is told; not what `take` gave back, where somebody else's address may stand by then, and least of all `person_emails`. When it fits no more, a change waits for a person again, and closing is `Unclear::NoLongerFits`: tell it as "could not be made sure of", never as closed. That also catches most apps that give an id out twice |
| **Accounts that another login system made** | They have its id, so each is `Unclear::AnotherId`, which says whose id stands there. Whoever moves here from another system meets this with everybody. A person says yes to a named account, or to a list of them at once that shows for each who it is here and there. Only then does `App::take_over` put our id in the place of the other one. It wants the account exactly as they saw it, and nothing in the crate calls it. It is given `Everybody`, and does nothing when the id in the account is one of theirs, or when the account is just as much theirs. Whoever has an account with our id already takes no second one over: the step is `SeveralAccounts`. An `externalId` that is no text (an object, a list, a number of more than 64 bits) is such an id too |
| **An id of ours whose person has left** | is another id as well, and the yes for each named account covers it: `App::take_over` does it where the app takes our id later. In an app that keeps our id as it was made (`KeptAsMade`) the old id stays for good and nobody can take it out. There the yes is kept with that id beside it (`Person::other_id`), and counts like a first yes while the account still has that id and still fits |
| **The app's id** | `take` gives back the account. Keep its id with the membership (`Person::account`): from then on the account is known by it, whatever happens to addresses, and it is the only way for an app that does not keep our id |
| **Which address** | `Profile::address` is only what `Tx<AsPerson>::profile(owner, Some(through))` gives (`crates/store/src/oidc.rs`), never `person_emails` or `memberships.address` read for it: an admin could write one address after the other and learn from the app which of them the person has shown elsewhere. The branch `written-addresses` adds that the person has to have said that it is theirs |
| **Nobody without an address is closed for it** | When that gives none, the person is neither `Have` nor `HaveNone`, which would close what they have. Leave them out and say so on the page, since an account that they have then stands among those not known here. When they say later that the address is theirs (`Tx::say_theirs` on that branch, which queues nothing), a job has to begin |
| Whoever leaves | is closed only by the app's id or ours, never by address. For an app that keeps no id of ours, a membership without the app's id closes nothing, so its preview has to be done first |
| Others who lead to one account | Two people here can have one address, and one account can have the addresses of two. The preview and `App::look_up` both say so, of everybody here (`Everybody`, above) |
| **One app id belongs to one membership** | An app that keeps no id of ours, or never takes it later, cannot show that an account went to somebody else. So a unique index on the app and its id, **which must never be dropped**, and whoever takes an account over takes the id from the one who had it, in the same transaction. Else whoever had it leaves, and the account of the one who has it is closed |
| **A making that ended unsure** | At an app that keeps no id of ours: the account is made, the answer is lost, and the person leaves before the next try. `look_up` then says `Nothing`, and the account stays open. The crate cannot know it. 33 writes it down before it asks, and the report on a leaver says it |
| **An app that answers 400 or 404 past its last page** | That is the end of its list when as many were seen as the app says, and `NotScim` otherwise |
| **An app that counts one more than it shows** | Nobody new is made there (`LeftOut`). Safe, and the page says why |
| Unclear | `take` of such a step is `Fault::Unclear`, or `NotSure` when the list was short. It is never done, and nobody is told that it was |
| Still different afterwards | An app that writes a name in its own way takes a change and shows the same difference again. `take` gives the account as it is, so a job must not go on until there is none |
| `NotSure`, `StillOpen` | Worth trying again, since some apps show a change only after a while. That has an end, a day as this ticket says, and then a person is told that the account may still be open |
| **A time limit for a whole list** | is the program's: with one new account on each page of 1 MiB, the crate's own limits allow 2,000 requests, 78 seconds in a debug build with an app that answers at once |
| `Different` | Somebody changed something in between. For a preview: a new one. For a job: look up once more |
| Two at once | One person's jobs run in order, as this ticket says. Two that make the same person at the same moment could both find nothing |
| A preview | is as large as the app's list, up to 20,000 accounts. `Listing` is not kept anywhere; one that stopped goes on only in the same program |

**Between the yes and the doing**

What somebody in the app may have done to the account since it was seen, and what `take` does then. "Ours" is an account with our id in it, which says itself whose it is. `Different` touches nothing: a job looks up once more, and a person is asked again.

| By then | To keep a match | To change, or to open again | To close | To delete |
|---|---|---|---|---|
| Its addresses, user name and name are somebody else's | `Different` | `Different` | ours: closed; otherwise `Different` | `Different` |
| Its address alone is somebody else's | `Different` | `Different` | ours: closed; otherwise `Different` | `Different` |
| Somebody else's address stands beside theirs | ours: kept; otherwise `Different` | `Different` | ours: closed; otherwise `Different` | `Different` |
| The same, and the change was made before | | `Different` | | |
| Another user name that is no address | ours, in an app that makes them itself: kept; otherwise `Different` | `Different` | ours: closed; otherwise `Different` | ours: deleted; otherwise `Different` |
| Another name alone | `Different` | `Different`: they saw another one that is replaced | closed | deleted |
| Closed | `Different` | `Different`; to be opened is what it was | taken as done | taken as done |
| Gone | `Different` | `Different` | taken as done | taken as done |
| Another id, our id where none was, or our id is out | `Different` | `Different` | `Different` | `Different` |
| Closing means deleting now, or no longer | | | `Different` | `Different` |

For "somebody else's address", `take` counts every address that was not in the account when it was seen, but for the one that Robin is to have: it knows nobody else, so it cannot tell that one which was Robin's is Kim's by now.

Each cell is tried in `yes::a_yes_does_nothing_to_what_is_somebody_elses_by_then`, for apps that take our id, keep it as made and keep none; the two that are not about the account in `yes::what_was_done_before_is_not_theirs_when_another_address_came_into_it` and `yes::a_yes_to_closing_is_none_to_deleting`. What waits before there is a yes is in `yes::an_address_that_is_not_known_as_theirs_waits_for_a_person`, for each kind of app and each step that writes. **Courses by chance** (`courses`, 1,000 in each run) hold one sentence: nobody's account gets another person's address, unless a person said so and read both names. People come, move and leave in them, addresses go from one to the next, and accounts are handed on, to outsiders as well, also between the look and the doing. An address that comes into an account with our id between the look and its closing is closed with it, and no step says it. `take` answers with what it saw right before it wrote (`Taken::before`), so that the report can say it. An account that says neither an address nor a user name is told apart by its name. `App::take_over` stops for anything at all that is different. After a change, an account that is somebody else's by then is not given back, since its id would be kept. **What no table covers:** the moment between our last look and our write, for which see "Not checked".

**What `Outgoing` needs** (`crates/hallkeep/src/outgoing.rs`), so that it can be a `Sends`

- GET, POST, PUT, PATCH and DELETE. The headers `Authorization` (`Request::authorization`, a secret), `Accept` and `Content-Type` from `Request::media_type`.
- The answer's number, its `Retry-After`, and its body, also of an answer that is no yes. Up to `LONGEST_ANSWER` (1 MiB); more is `NotSent::TooMuch`.
- An address that may not be asked is `NotSent::Address`; everything else that goes wrong is `NotSent::NoAnswer`, also when the request may have got there. A redirect is given back and not followed, as today.
- It sends nothing a second time by itself.

**Decided here**

- **Accounts only.** `Ways::groups` is there, and nothing reads it yet: groups are 33's.
- **`externalId` is the membership's id.** One from somewhere else is replaced only by `App::take_over`, for a person's yes to that account.
- **Two addresses are the same** by `core`'s rule and without regard to capitals. What is no address is nobody's.
- **What an app does not show is counted** (`Preview::unread`), since whoever is missing from its list looks as if they had no account.
- **An app that says yes and leaves the account open** is `StillOpen`.
- **Other addresses of a person stay.** The main one is replaced. PUT sends back all that the app had, letter by letter where nothing changes, since a number of more than 64 bits is rounded when it is read. Only inside `emails`, when the address changes, such a number would be.
- **An id that is a number of more than 64 bits is none,** since two of them could read as one.
- **No filter with more than one condition, for any app,** so there is no setting for it. Where an app cannot find by address or by our id, its whole list is read.
- **Of an account's addresses, twenty different ones are read,** whatever their capitals, the main one always. Whoever has more has one that is not known as theirs among them, unless all twenty are.
- **What an app writes in an error is not kept,** apart from the one word `uniqueness`.
- **A name is never taken apart,** since 33b, as 35c has it. An app is told the first and the last name that the organization has said, and nothing in the place of what is missing. Where the app cannot do without both, whoever lacks one gets no account: the step is `Unclear::NoFullName`, by name, and waits until somebody has said them. An account that is there already keeps the names that stand in it.

**Measured:** the same cases against nine stand-ins and against `scim2-server` 0.11.0 in six ways of asking it, the latter in about a minute. Each of making, changing, closing and deleting is stopped after every request, in five ways, and tried again: never a second account. Eight apps, seven of which say what is not so, in five ways of asking them. 455 mutants of the crate with its own tests: 402 caught, 50 do not build, three got through. Two of those have a test since, and a second run over their functions caught them; the third is whether a list of exactly 16 MiB is still read. An earlier count of 3 missed of 334 was wrong, and a reviewer's 39 of 342 right: `proptest` had written an input that failed for a real fault into the copy, and it failed for every mutant after that. The fuzzer `scim_answers` ran five minutes over five kinds of `Ways`, 6.3 million inputs. Before that it had found that the id of an account, which can be an address, was in the `Debug` of a request.

**Not checked**

- **A real app.** What Slack and GitHub do is taken from their papers of 2026-12-27, and what a real one does differently cannot be known here. Before an app template says that provisioning works, somebody connects that app once.
- **An id that the app gives out a second time,** which the standard forbids, cannot be told from the first in an app that does not take our id, when the account has an address or the user name of the person who had it before. Otherwise it no longer fits, and nothing is done by itself.
- Slack's `userName` has at most 21 letters. That it makes one out of an address is what its papers say; the stand-in does it that way.
- Somebody who changes the account in the app between our last look and our change is overwritten in the same fields, and by PUT in all. `ETag` is not used.

## Result of 33b

Built 2026-12-27. Nothing makes a connection until 33e, so it reaches no app.

**What there is**

| | |
|---|---|
| Tables | `provisioning`, `app_accounts`, `provisioning_previews`, `provisioning_steps`, all in 0045. What 33c and 33d fill has its columns already: `wanted`, `seen`, `waits`, `unsure_since`, and all of the last two tables. Nothing writes those yet |
| `core::provisioning` | The connection and a change to it, what of it waits for a person, and `Provisioning`, by which the store is asked. `Ways` and `Closing` moved here from the crate, since the store saves them and `core` judges them |
| The store | Connect, change and remove, each counted in the app's version. For what runs by itself: the connection with its sealed token, stopping it with a reason, what is known of an account, the address that is about to be told (`note_address_told`), and keeping an account (`keep_account`) |
| `Outgoing` is a `Sends` | One request has 30 seconds for all of it, where telling an app that somebody signed out has 10. Neither was measured at a real app |
| In the crate | An error past the last page is the end of a list; a yes to an id that stays is kept; `take` gives back the account as it was right before |

**Decided here**

- **No events of their own.** Each change is `app_changed` with fields that begin with `provisioning.`, as 32 does it with `saml.`. The token is there as "given" and nothing more.
- **`changes_app_accounts` is a reason of its own to wait:** another host, closing by deleting, nights that put right, how the app keeps ids. It is asked about before anybody has the app too, since the accounts there can be older than the app is here. Going back to deactivating, or to nights that only show, does not wait.
- **The first connection does not wait for its host or its ids.** Nothing is done there before a person says yes to the preview. Closing by deleting and nights that put right wait even then.
- **Another address, also on the same host, puts the connection back to being set up.** The yes was to what stood at the old one. Another host needs the token again.
- **Another host starts from nothing.** An id there is somebody else's than the same id here, so all that is known of the accounts goes, with each preview, in the same transaction. The answer and the log say of how many (`ProvisionedApp::forgotten`). Each connection to a host has a `place` of its own, and whatever keeps something of an account names the one that it asked: a run that began before the move, or before the app was removed and connected again, keeps nothing (`NotConnected`). The token is not compared, since an account that was made right before a new one has to be kept.
- **Another address, token or `Ways` lets a stopped connection go on.** Nothing else does. Stopping names what the app was asked with, so an answer to the token of before stops nothing.
- **An agent removes a connection alone only while no account is known.** From the first one on a person has to say it (`changes_app_accounts`): every yes that people gave goes with it for good, and the accounts of whoever has left cannot be closed from here any more. That it is asked for in words comes with 33e.
- **Of the addresses told, the last 200 are kept.** One that is left out is not known as theirs any more, so a person is asked: the safe side.
- **Whether an app needs both names is `apps.needs_full_name`** (35c), and no setting of the connection: `connection_of` gives it along, and `App::new` takes it. So 33e has nothing to ask there. For 33d: whoever lacks a name stands in the preview with the way to say it.
- **Somebody's address is asked for also where the account that is known has it.** Another one can have it too and be somebody else's. That is one or two requests more for each look at one person.
- **An app that keeps no id refuses `take_over` first of all.** No id is in the way there, and the first yes does it.

**What everybody costs,** measured with 40,000 members who all have an account in the app and 2,000 open invitations (a release build, Postgres on the same machine): 42,004 rows, 100 to 150 ms to read and to sort them by address, account and id, and 7 µs for each step that is held against them. A job reads them twice, for the look and right before the doing, so about 0.3 s. **For 33c:** a run over 5,000 people that reads them for each step would keep the database busy for about 20 minutes. One reading can serve all steps that are taken within a few seconds of it.

**Tried:** the id of an account goes to whoever takes it over and is gone from whoever had it, with ten at once; two people with one id are refused by the index alone, and that test fails without it; another organization sees and changes nothing; each risky change by an agent waits, and nothing of it is saved. `Outgoing`: each method and its headers, a redirect, answers that break off, 1 MiB and one byte more, an answer that drips, addresses inside the network.

**Left**

- **For 33c:** all of it is in the Result of 33c.
- **For 33d:** the yes to an account by a person, and with it the event that says whose an account is, which waits as `changes_who_is_who`. The way out of `SeveralPeople` and `SomebodyElses`, and what else stands for 33d under "Whom a step is held against". A `SomebodyElses` names the person and not the account, which the page needs as well.
- **An app with accounts that are known is removed by a person,** since `removing-waits` (PR 166) is on main. It counts the accounts, and not the yeses that were given.
- **For 33e:** that the address begins with `https://` is refused by `App::new` and not by the store, which wants one with a host, and no name or password in it. Whoever saves it asks the crate first, with the token.

**Not checked:** a real app; whether 30 seconds are enough for one with very many accounts.

## Result of 33c

Built 2026-12-27. The jobs run, and find no connection before 33e. No migration was needed.

**What there is**

| | |
|---|---|
| Find | `Store::find_accounts`. It is begun where an event is written down (`Tx::follow` in the store's `audit.rs`), so a new way to change access has it by itself. By hand it is begun by `say_theirs`, by a change to the connection and by `keep_account` |
| Settle | `Accounts` in `hallkeep`'s `provisioning.rs`: one look, one step, and what came of it in `seen` or `waits`. `Waits` in the crate says what a person has to do |
| The held job | `hold` in `jobs.rs`: held on to every 30 seconds, let go of when the database has not said yes for 110, and after ten minutes the connection stops as `TooSlow` |

**Decided here**

- **The hourly look is a chain.** Each look queues the next while the connection is on. So the jobs' own scope reads no connection, and an app that is stopped costs nothing.
- **Closing has its own kind of job,** and with it a line of its own that no making can fill. Making waits for it, up to a minute in the job and then as when the app is silent. Somebody about whom the app has answered, and who is tried again later, holds up nobody.
- **A connection that is stopped or being set up is not used,** but whose name or address changed is counted all the same. When it goes on, that is found.
- **After a new token** the state is `NewToken`: the look asks for the hundred accounts that were seen last, one by one, and one that is there and still theirs is enough. With none, the connection is being set up again. What is known stays, for whoever gives the right token after all.
- **What was found by itself takes nobody's account,** with one exception: an app that has just made an account with an id gives that id to whom it was made for. A yes by a person since the look began stands above that too.
- **Only the token stops the connection at once.** For a 403, a redirect or an answer that is no SCIM, the app is asked for something that is about nobody. When that is answered, it is said of the one person.
- **Before a step is taken, everybody is read again,** after the app has answered. Those who ask at once share a reading, and the look before may use one of the last five seconds.
- **Right before anything is written in the app,** how it should be, the connection and the known account are read once more (`AsRead`). When one of them is another by then, nothing is sent, and it is looked at anew. **What is left:** the one request that writes. Whoever comes back while the app has it is deleted all the same, and gets a new account.
- **"May have been made" is noted at every app,** right before the request, since an app can make an account after we have stopped waiting. That none is there counts only when the look began ten minutes after the request (`MADE_LATE`). Until then the closing is tried again, and holds up nobody. **So it is also when an account was found meanwhile,** since the next try can have made that one, and the first request be done after it is closed. An app that takes longer than that is not seen.
- **After a day without an answer** all that is as old in that line is given up with it. **A closing has a day of its own,** from when somebody was to be out, also when their job was about something else before.
- **An agent asks before it removes a connection as soon as the app was told anybody's address,** and not only once an account is known by its id. So `known` counts people of whom either is there.

**Tried:** each job stopped at each request and ended by another copy, against three kinds of app (our program ends, the request does not get there, or the app does it and nobody hears of it; an app that says it failed is the same to a job, and the crate tries that); somebody who leaves at each request of the job that makes their account; a copy that comes back after another did its job; a change before and after the look that finds it; an id that is given out again; the token of another customer of the same app. Whatever changes who can open an app is looked for: the walk over every change in the store compares it with a look at everybody. 28 guards were taken out one at a time, and each made a test fail. 5,000 people in one group are found and queued in 2 seconds (a debug build).

**An app that is removed** (`removing-waits`) counts the accounts whose id or address is known, with the connection's row held. Whatever writes those holds it too. What a look or the end of a job writes does not count, and does not hold it.

**Left**

- **Somebody who is still to have an account** is made one again at the next try when none is there, as 33a has it. An app that does the first one late, and takes an address twice, then has two. **Where it keeps our id,** the next preview shows that, and so does the day when they leave: a person is asked. **Where it keeps none,** nobody sees the second one but in the ten minutes, and it stays open when they leave.
- **For 33f, a sentence in the report on leaving,** only for an app that keeps no id of ours: "This app does not keep Hallkeep's id, so a second account there with the same address would not be seen. Look for one in the app."
- **For 33d:** at an app that cannot be asked for an address the whole list is read for each person. A first run over many needs one reading of the list for all.
- **For 33f:** an account that a job makes, changes or closes has no entry in the log yet, only `seen` and `waits`. And the button that begins anew: it counts up `wanted` and begins a look.
- **Somebody who is disabled in the whole installation** keeps their accounts in apps, since an organization's scope does not see that. They get into nothing by us.

**Not checked:** a real app; the jobs through `Outgoing` as a whole; what 5,000 first accounts cost in an organization of 40,000, where each step reads everybody once more, for 100 to 150 ms.

## Result of 33d-1

Built 2026-12-28. A list can be read, kept and shown, and a yes to the whole of it is carried out. Nothing can ask for one before 33e. No migration was needed.

**What there is**

| | |
|---|---|
| Read | `Store::ask_for_preview` queues it, and `Accounts::read` in `hallkeep`'s `provisioning/reading.rs` does it. An app that asks to wait is waited for, up to five minutes in all, and the list goes on where it stopped |
| Show | `Store::last_look`: the last preview with its numbers, and whether another is on its way and what is wrong with it. `Store::preview_lines`: its lines by page, in the order of `Kind`, whoever needs a word first |
| Yes | `Store::agree_to_preview`, with a `Part`: `usual`, which is the first yes, or `deletions`. In the log it is `accounts_agreed`, with how many of each kind |
| Do | Settle of 33c, by `Waits::Agreed` beside each person's account |

**Decided here**

- **A yes says which preview it is to and nothing more.** Nothing in a preview ever changes, so its id is enough, and nobody has to send its print back.
- **A yes to the whole is refused** when the preview is an hour old, had a yes before, or is of another connection, and when somebody has come to the app or lost it since. It is not refused because a name or an address changed: that person alone is asked about again. **So no second account is made** when an account was to become Robin's by an address that Robin does not have any more by then. Robin waits, with that account and what would be changed in it, until somebody says yes to that, the account is somebody else's, or a new preview is agreed to that says "made".
- **A preview and every yes to it are of the connection as it was:** the address with its path, the token, the ways, what closing is, and whether both names are needed. With another one all previews are gone, also those with a yes, and whatever was agreed and not done yet is a question again (`take_yeses_back`). Whoever waits is looked at once more: somebody who left and waited to be deleted is out at once when closing becomes turning off. Whether nights put right is no part of it.
- **Deletions are agreed to after the first yes,** by the same preview, so within the same hour. Later it takes a new one. **This is for those who are in the preview, and for whoever waited for a person before.** Somebody who leaves after the first yes is deleted without another word where closing is set to deleting, as 33c has it: that is what whoever chose deleting was warned of.
- **A yes counts only while it is kept,** and that is read once more right before anything is written in the app, as in 33c.
- **A new token before any account is known takes another yes,** as a new address does. Nothing there could tell whether it is the same customer of the app. That is so too when the first token was refused before anybody had an account.
- **Whoever leaves before a yes was carried out is out all the same.** The yes said whose the account is, so it is closed as the app is set to, deleting too, as long as the yes counts and no address came into the account since (`provisioning/leaving.rs`). The preview says so.
- **Whoever leaves with a question goes on waiting,** and is named in the preview, for as long as that account is open and nobody else's. So it is also when a yes was given up, refused, or taken back by another connection: what was asked or said yes to stays beside why it was not done (`Undone`). Of several accounts none is left out, also beside one that is known. A yes to the whole closes the account where no address in it is strange, and otherwise leaves the question.
- **A yes to deleting never outlives its day,** also when the app was away or refused it meanwhile. It is a question again then, with why the app refused beside it (33d-3).
- **An agent's yes waits for a person also where agents need no approval.** An agent sees who here is in the preview and under which kind. What the app has of them it does not see, and of all other accounts only the number. A key that is for some apps has only those read.
- **Whoever has not shown that their address is theirs** stands there as `not_told`. The app is not told of them, and nothing is done. **That is the address of `Tx::profile` for the preview as for the job:** said here and shown, and whether it is shown is looked at only for who said it, so that the page tells nothing of an address that an admin wrote (R43). A preview offers them no account. Where a job comes to them all the same, after a yes or as somebody new, their line stands among who waits as `not_told`. It is no question to anybody: there is no yes to say to it, and it counts neither as waiting nor as being done, so no list of work and no letter comes of it. **So it is where another address is written for somebody who is asked about:** they have said nothing of that one, so the question is over, with every yes to it, and whoever waited for it to be answered first can be answered. Somebody of whom nothing was asked, and who never said an address, has no line. The look of each hour takes them up, so their account is made within an hour of their having shown it, whatever it was that showed it. An account that has to do with somebody here and is not to be theirs is `of_others`, apart from those of nobody: they cannot open the app, or are `not_told`.
- **Whoever is deleted without a word is shown as that,** `delete_at_once`: the app is on, closing is deleting, they have lost the app, and nobody was asked about them. Whoever stands under `delete` takes a yes. The yes to the whole makes no question of the former.
- **Where the app counts more than it shows and cannot be asked for one address,** nobody new gets an account. The preview says that of each before the yes (`left_out`).
- **A list that cannot be read stops an app that is being set up,** and says why. One that is on goes on, since only the look at the whole is missing: it is asked for one account first, and only when that is refused too it stops. Until the list can be read, the look says what was wrong.
- **The shared list** is for whoever never had anything to do with the app, on the first try alone. Eight lists are kept at most. The fresh look comes when nobody waits for a first try any more, ten minutes after the list at the earliest.

**Tried:** the kinds of app of 33c, each with a yes that is stopped at every request in three ways and carried out by another copy. 24 guards were taken out one at a time, 21 more in the round after the first reading and 39 in the second, and each made a test fail. For 20,000 people with as many accounts that are nobody's, a yes takes 2 seconds and the reading 9, both in a debug build beside a stand-in. **The first try at that size failed:** Postgres held each row against each, and the yes ran out of time. The test with 20,000 stays.

**Left**

- **For 33d-2:** all that the table above says, and with it `SeveralPeople` and `SomebodyElses` naming the account. Also why a deletion was refused: `provisioning_steps.outcome` is there for it, and nothing writes it yet.
- **For 33e:** the texts of the two new refusals are there (`app_provisioning_stopped`, `preview_outdated`). An agent's yes has to get its person's within the hour.
- **For 33e, before anything can be connected (decided by the lead, 2026-12-28): the name that an app from another login server has for somebody.** Such an app can be told a name of its own at sign-in (`known_elsewhere.name_there`, where `app_person_ids.tells_name` is set). Provisioning does not know of it: it writes the address over a `userName` like "member there", in an account with our id and with no question. An app that finds people by the name it hears at sign-in then refuses Robin, or makes a second, empty account.
  - **Where `tells_name` is set and there is a `name_there`, that is the `userName` that we make and expect.** An account that carries it counts as right, in the preview too.
  - It goes in where a `Profile` is made (`should` in `provisioning.rs`, `told` in `provisioning/reading.rs`), and in the crate where `userName` is written, compared and asked for (`taking.rs`, `matching.rs`, `app.rs`). The store reads it as `oidc.rs` does.
  - **Shown by** an app moved from another login server whose people keep the name in both ways, at sign-in and in their account. 33d-1 touches none of these lines, so it is not in it.
- **For 33f, the report on leaving** names each who waits after leaving: `app_accounts.waits` of somebody who should have none, with the account in it (`Waits::account`, or the ids of `SeveralAccounts`). Nothing in the report says it yet.
- **An account that was known is gone, and a yes gave another one:** whoever leaves then is asked about that one, though the yes said whose it is.
- **An account that an app made more than ten minutes late,** for somebody who has lost the app meanwhile (33c), is found by the next preview. Where the app keeps our id it stands under what closing is, as theirs, and the yes to the whole closes it. Where it keeps none it is `of_others`, or `of_nobody` when they have left the organization too, and then somebody closes it by hand in the app.
- **An app that sends ten accounts at a time** can be read up to nearly 20,000, since a list ends after 2,000 requests. Then it stops as `too_slow`.
- **An address can be theirs in the preview and not when it is their turn,** since the organization does not see whether it was shown to be theirs elsewhere. Then "made" was said and nothing is.

**Not checked:** a real app; the reading through `Outgoing`; memory with eight lists of the largest size.

## Result of 33d-2

**There is:** who waits, the yes to one and to many, and "this is Kim's now". **33d-3 has the rest,** since this came near 1,500 lines: the limit on deletions in a day, why an app refused a deletion, and the daily look.

| | |
|---|---|
| Who waits | `Store::accounts_that_wait`: each with what a yes would mean (`YesTo`), whether it is to be given alone, and a print of what they wait with |
| Yes | `Store::agree_to_accounts`, for up to 100 who are alike, all of them or none. In the log it is `account_answered`, one for each |
| Do | Settle, as for the whole. `App::take_over` for an account with an id from elsewhere, `App::hand_over` for one that was somebody else's here |

**Decided here**

- **A yes by name is to what somebody waits with, and not to a line of a preview.** A list can say less than the account does, and would ask the same for ever. The print is of all that is kept of the question, so with anything in it changed the yes is refused (`question_outdated`).
- **Alone** is answered whatever names somebody else here. The rest goes together when the yes means the same for all.
- **It takes a role that reaches everybody whom the question names:** whose the account is to be, whose it was, and who has an address in it. Closing and deleting are no exception. An agent whose own role does not reach them is refused at once, as with a SAML id, and the request of one whose role does waits for an owner. Whoever has left holds no role, so it is the one that they left with, which the log has (`membership_ended`); where the log does not go back that far, it takes an owner. The yes to a whole preview stays with whoever looks after apps: it closes only for whoever has lost the app already, which is theirs to say as well, and it gives nobody an account that is known as somebody else's, also of somebody who has left and whom nothing in it names any more. The one exception is an account that the app has our own id of its new person in, and no strange address: then the app has given its number out again. **If a whole preview ever gives somebody's account to another, it needs what the yes by name needs** (`refusals::a_yes_to_a_whole_preview_gives_nobodys_account_to_another` holds that it does not).
- **The id of somebody who has left is somebody's,** also where nothing is kept of them for this app. They are named (`Waiting::had_by`), and the yes is to this one alone. An account with such an id that is another person's too, by an address, would be taken from two: nobody can say that here, and it is put right in the app. An id that is nobody's in this organization is one from elsewhere, and no more is said of it.
- **Whoever answers an agent is shown which account it is,** by its name, user name, addresses and id in the app, and the yes is to that one (`Asked::accounts`). The log does not have it, and the agent is not told it: `Approval` comes out of the store without it.
- **"This is Kim's now" is an answer to Kim's question,** `SomebodyElses` or `SeveralPeople` with one other person. Robin loses the account in the moment when Kim is written down as having it, and not with the yes: else Robin's own job would find it by our id again. Until then Robin's jobs leave it alone, closing too, for as long as the yes counts.
- **A yes for one ends what was said of the same account for everybody else.** Their yes becomes a question again and is not dropped: a deletion that waited for a word would otherwise be done without one, should the later yes run out. Nobody can answer that question while the later yes counts. Once the account is known as Kim's it is gone, and of several accounts the rest is still asked about. Whoever is at work on it for Robin reads `wanted` right before each request that writes, so it stops there. What the app has been sent before that is done.
- **The preview asks what a turn asks,** also of somebody who is here and whose earlier question no address leads to any more. One rule says so for both (`asked_about`).
- **Two whom the organization shows with one address** get no such answer. Whatever was said, both would lead to the account again.
- **In an app that keeps our first id for good, Robin gets no second account,** since the app could not tell the two apart. Robin waits, with Kim named. Whoever has left does not wait for it.
- **Whoever leaves after a yes to an account with an id from elsewhere is out of it,** also before our id took its place.
- **A leaver's account with an id from elsewhere that nobody said yes to** is closed by hand in the app: nobody can answer it here.

- **For 33e:** `accounts_that_wait` and the other reads ask for no role, as no read in the store does, so the route has to (`Permission`). A member who only opens apps gets none of it.

**Tried:** each kind of app, with the answer to every request lost once. 52 guards were taken out one at a time, and each made a test fail. With 5,000 people who wait, a look for who else was asked about one account takes 10 ms.

## Result of 33d-3

**There is:** a limit on deletions in a day, why an app did not delete, what took the app from whoever waits, and the daily look.

**Decided here**

- **A fifth of the accounts that are known in the app, at least 3 and at most 10,** are deleted within 24 hours without a word. The rest is turned off and asked about, by name or in a preview. Where the app turns nobody off, the account stays open and is asked about. A yes to deleting has no limit and takes nobody's room.
- **The limit is counted in the log.** `account_deletion_sent` is written before the app is told, under the lock of the connection, so many jobs at once do not get past it. One whose answer was lost counts too, and the same account counts once. The entry has the digest of the app's own id and not the id: agents read the log, and get no text of an app that nobody here wrote.
- **Whoever was turned off stays known with the account** until somebody has answered. When it is opened by hand in the app, it is turned off again.
- **Why the app did not delete stays with the question** (`Refused` or `GivenUp`), and the next look does not wipe it. It takes another yes. `provisioning_steps.outcome` stays unwritten: a yes by name has no line there.
- **What took the app from them** (`Waiting::lost`) is the last change in the log that took one of their ways to it: a membership that ended, the app closed to the organization, access that was taken, or a group that led there right before and is gone or that they were taken out of. A change that took nothing from them is passed over. Where the log cannot tell of a later one whether it did, as when a role in the app went, nothing is said.
- **What is deleted is the very account that was seen.** One that was opened, closed, renamed or changed in any other way since is asked about anew. One that was found in a list is read by itself first, since a list can say less. When an app says it otherwise each time, it is turned off and asked about. Right before it is written down that the app is told, under the lock of the connection, it is read once more whether they still should have none.
- **A fault of the app is no deletion,** and neither is a 404 that is not the standard's: the account was closed before, so that it is closed says nothing. It is tried again, and after a day asked about again. An app that says yes and keeps the account closed has done what it does.
- **The daily look** is a job of its own per app, between 0 and 6 UTC at a moment that comes from the app's id. The hourly look at who can open the app queues it. Where putting right is on, it only has each of those settled whose account is not as it should be and who wait for nobody, so a deletion goes through the limit there too.
- **Two that were left from 33d-1:** whoever may have an account that nobody could tell of is shown under `asks`. What a yes covers says that a closed account which is matched is opened again.

**Known:** somebody with a turned-off account beside other open ones is asked about the others, and the one that was turned off is then never deleted. A preview's `delete_at_once` does not say that some of them may wait because of the limit; 33g has to. Where an app's list says less than the account, a yes to the preview deletes nothing and it is asked about again; a yes by name deletes it.

**Tried:** 42 guards were taken out one at a time, and each made a test fail.

## Result of 33d-stays

**There is:** an App account that its person still uses stays, and whose an account was is kept for as long as there is the app. Migration 0074.

**Decided here** (1 to 4 with the lead)

- **Somebody still uses an account** when they have the app without the organization that has it: through another one, a customer of the app included, by themselves or by a group. An app that is only open to an organization where they belong is none that they have. An organization that has ended counts until it is removed for good, since it can be brought back and a deleted account cannot; nothing that is said tells that it has ended. It is asked in the person's own scope, and nothing is written of it but the yes or no (ADR 0002).
- **It is asked right before each request,** with whatever else has to be as it was: closing, deleting, giving the account away. While it is so, nothing is sent about them, and what they had as a member is no longer told to the app. No yes deletes the account or gives it away (`account_stays`, 409), and none that was said before is carried out. What can be done all the same is done in the app itself.
- **One sentence for all:** "leaves the account of X in the app Y as it is, because they still have this app". It is in the log once, and names no organization and no way. A preview shows such an account as `stays`. Nobody is asked about it: what they waited with is kept and not shown, and a yes in it is a question again.
- **Whose address is in an account uses it as well,** when they have the app without this organization: another member who is named beside it, or somebody of whom the app was told this address already (which that is, "Result of told-addresses" says). They need not belong here. Of every other address the answer is the same whether or not anybody has it (ADR 0002). Such an account is closed, or made somebody's, by no yes, and is not closed without one either: somebody is asked, and the question says that it is still used (`Waiting::is_still_used`), also where no yes answers it and the account can only be closed in the app. A name is said only of who is a member here. A yes to several at once that is refused has the ids of those members whose accounts stay.
- **Asked again once a day,** by the hourly look at who can open the app, and only for the accounts that stay. The daily look at the app is not used for that, since it hangs on the app's list. Once they have lost the app everywhere, the account goes on as it would have, with the limit on deletions and its yes. The log then says that it was closed, and no reason.
- **Whose an account was, outlives the connection.** When the app is connected to another place or no longer connected, the ids go into `accounts_once_known`, without a name or an address. They count as a sign of whose an account is, so a yes that gives it to another names whoever had it, and takes a role that reaches them. Whoever had one is looked after by the next connection too, in its preview as well: the account stays or is closed as before where our id in it says that it is theirs and nothing in it is strange, and somebody is asked otherwise. It is forgotten when a person has said whose it is now, when the account is gone, and with the app, which is one more thing that goes for good with it.
- **An id of ours in an account counts in every app,** also in one that is said to keep none.
- **Only a list says that an account is somebody's** and the account itself does not: its number is kept, so that it is looked at by itself, and a person is asked.

**Known:** an account with an address that the app never had from us can be deleted by a yes, also when it is the address of somebody who has the app elsewhere. The yes shows the address. An app at another place can give the same id to another account, and then somebody is asked once too often. After the app was connected anew, nothing says any more which addresses it was told for somebody who has left. So a deletion then takes a yes, and where the app keeps no id of ours the account has to be closed in the app. Whoever removes the app here and adds it anew begins with nothing known.

**For 33f:** the report on whoever leaves says the one sentence of an account that stays, the same for a customer and for another organization.

**Tried:** 67 guards were taken out one at a time. 63 made a test fail. That a known id is asked for by itself before a preview matters only where the app's list leaves it out, and it is asked for again when it is their turn. That a membership has ended, and whose access it is, the walls of the person's scope hold as well. In which round somebody is asked is no more than a choice.

## Result of 33e-1a

**There is:** three routes at `/apps/{app}/provisioning`. GET shows how an app is connected, PATCH connects it or changes that, DELETE removes the connection. Nothing is done in an app by them: that takes a yes, and its routes are 33e-1b, with the look, the preview and who waits. The command is 33e-2, files and plans are 33e-3. Until then an app that is connected stays at `setting_up`, and a note says so. No migration was needed.

`AppSetup` in `core` is what the API is handed to connect an app with, and `Setup` in `scim` is it, so the API still knows no protocol.

**Decided here** (the first with the lead)

- **Two apps of one organization are not connected at one place.** A second one is refused and names the first (`address_connected`, 409), before the app is asked anything; of two at once one is saved. A place is the origin and the path, however they are written. So several workspaces of one app that share an address, and are told apart by their tokens, cannot be connected side by side in one organization.
- **Across organizations nothing is said of it.** But whether somebody still uses an account (33d-stays) is asked of the place and not of the one app: whoever has another app of the same organization that is connected there keeps the account. Where both know the account by an id and the ids differ, it is another account and does not count. Of what another organization has connected nothing is asked (33e-1c).
- **An app is tried before it is saved,** whenever a token is given: it is asked for one account. When it does not let Hallkeep in, nothing is saved and the log has nothing. So an agent's request is tried as well before a person is asked, and once more after the yes.
- **An address is looked at each time,** also without a token. One with a key after a question mark, a name or a password in it, or without https is refused in words that do not repeat it.
- **What was tried is what is saved.** The change is tied to the version that was read before, so the token goes to no address that somebody else gave the app in between. That one is told `version_old`, also without an `If-Match`.
- **What a try sends is held as whatever else Hallkeep asks of apps** (`outgoing`): only public addresses, or those of a network that the operator named; a name is looked up once, and what it leads to is what is asked; no redirect is followed. Whoever sent it is told one of a few things in our words, and nothing of what was answered.
- **Whoever may not connect this app has nobody asked,** a key that is good for other apps alone too (`Provisioning::may_try_app`).
- **15 tries at once for an organization, and one more every 4 minutes,** which is no more than 30 in an hour, over all copies of the program and for people and agents together. Each has 10 seconds: a request may take 15, and then Hallkeep would be blamed for a slow app.
- **Removing says how many accounts stay** as they are, and that nothing here can close them any more. So does a change to another host.
- **No file has these settings yet,** and it names them as left out.

**Tried:** 13 guards were taken out one at a time, and 12 made a test fail. That only this organization's apps are looked at when one is connected is held by the walls as well.

**Known:** an app that people only sign in to, and that is not connected, cannot be known to be at the same place.

## Result of told-addresses

**There is:** whether an account can be somebody's who has the app without this organization goes by the addresses that the app was told of them, and no longer by the one that is shown today. Each is written down as it is told: `told_addresses`, migration 0076.

**Decided here** (with the lead)

- **An address counts from when the app is told it, and goes on counting:** also when another one is shown since, when the person took it out, when the app was turned off and on, and when the log is gone. A later one counts when the app is told that. Of a customer that was made for the app, the address that is shown there and said to be theirs counts as well, as in 33d-stays, since the app's owner knows it.
- **It is written where it is told,** in every place that tells one: with a code and a refresh, for what the ID token says; at userinfo; in an answer by SAML; with a request behind a proxy. What an app does not ask for it is not told. An id or a name by which the app knows somebody counts when it is itself an address, also where the app gets no `email`.
- **It counts for the person and the app,** whichever organization they came through, since an app knows a person by one id.
- **What is kept is a hash with the app in it,** as with the names by SAML (0044), so the table does not show that two apps know one address. It is no secret, and of no use against whoever has a copy of the database: they try addresses until one fits. Nobody reads it but the person's own sign-in and the one question; no organization does, its admins neither. "The same place" (33e-1a) asks once for each app there.
- **An address goes from one person to the next,** and the app was told it of both. What it was told of the earlier one says nothing of an account that Hallkeep had made for the later one (`made_id`, 0076), as long as the address has been theirs without a break since before that (`made_at`): it is closed as any other. Else nobody can tell whose it still is: it was there before, the address was the other one's again in between, or the later one has shown it only since. Our id in it proves nothing, since a yes writes that into any account. The question says that it can be somebody else's (`can_be_anothers`). A person is asked, by whose yes it is turned off. It is not closed unasked and never deleted, also not by a yes to a whole preview, for as long as the earlier one has the app (`StillUsed::Unsure`). That goes for an address that the later one has shown to be theirs, and for no other in the account.
- **An account counts as made for somebody only when the app says that it made one,** with 201, and it has what was sent and no other address. An app can answer with one that it had. It counts no more once the account was another person's here, or another account was this one's.
- **Which addresses somebody has shown to be theirs is looked at only where a customer was made for the app,** and as much is asked where nobody has the address as where somebody does.
- **It is not kept with the log.** It goes when the organization that they came through is removed for good, with the person, and 30 days after the app is removed.
- **A database that takes no changes keeps nobody out who gets in today.** Userinfo and a request behind a proxy only read. When an address is new to the app, they write it down first, and where that fails they answer all the same and say so in the program's log (`address_told_not_noted`). It is tried again the next time. A code, a refresh and an answer by SAML write already, so there it is part of the same change.
- **What was told before 0076** is not known. Whoever had opened an app counts as having told it the address that they show, and an id from before that is an address.

**What it costs,** on the database of `scripts/large` (100,000 people, one app that 37,000 of them were told to, in ms on a busy Mac): a code reads 345 rows and not 340, a refresh 161 and not 156, a request behind a proxy 1,147 and not 1,145. That is one statement more for each, of 0.3 to 0.4 ms for the first two and 0.2 for the third, and the whole calls (35 to 100 ms there) cannot be told apart from those before. The first request that tells an app a new address has one small change more. 0076 took 15 seconds to fill in 477,000 rows.

**Tried:** 31 guards were taken out one at a time, and 28 made a test fail. That a row is the person's own is held by the walls as well, and that it is the app's by the hash. That only apps at the same place are looked through first saves work, since each is asked for its place again.

**Tried after that** (what counts as made for somebody): 12 guards, and each made a test fail.

**In its last round** (the address that goes from one to the next, and the time of the answer): over 979 pairs, an address that is known only to another organization took longer than one that nobody has in 472 and 513 of them, and in 491 and 492 with a customer made for the app. 13 guards were taken out one at a time, and each made a test fail. That as much is asked where nobody has the address is held by no test, only by that trial.

**Known:** an address that somebody showed before 0076 and has changed since is not in it. An address that only the jobs of 33 wrote into an account is not either: that account is known by its number. When the organization that they came through is removed for good, what the app was told there is forgotten, until it is told again through another.

## Result of 33e-1b

**There is:** the name that an app from another login server has for somebody, and three routes at `/apps/{app}/provisioning/preview`. GET has the last look in numbers, POST has the app's list read, `/{preview}/lines` shows each person and each account that is nobody's here, all of them or of one kind. Nothing is done in an app by them. Who waits, the yes to a whole preview and the yes by name are 33e-1c, with the four conditions that the lead has for them.

`Previews` in `core` is what the store did already. `AppSetup::step` turns what is kept of a step into what is shown, so the API still knows no protocol.

**Decided here** (the first by the lead, with 33d)

- **The name that an app hears at sign-in, where it is another one than the address, stands in `userName`,** and the address in `emails`. The app finds people by it, so it is looked for by that as well, and an account that has nothing else of theirs waits for a person. The name by which the app finds somebody else is as strange in an account as an address of theirs. Whoever has left is found by it no more. It is written down before the app is told it, as an address is.
- **What an app says of people takes `manage_apps`,** also to read: the lines. The numbers take `read`. An agent gets who it is and what would be done, and nothing of what the app wrote.
- **Everybody whom a line names** comes with their name (`others`), and not as an id inside what the app said.
- **An account that can be somebody else's** (`StillUsed::Unsure`) stands in a preview as one that a person is asked about, and its reason says that they may still use it, that it is only turned off, and that Hallkeep does not delete it. A yes to the whole does not cover it. It is asked of each account that would be closed, in a transaction of its own.
- **The night's look is told from one that somebody asked for** (`asked_for`), without saying who. One that whoever runs the machine asks for there is kept like the night's.
- **One place is one, however its address is written:** with letters as numbers, with small or large ones in those, with a dot after the host, or with a slash too many. Which host a token was given for is asked as before.
- **A list goes on where it stopped** by the place of the last line, and one that is no place is refused.

**Tried:** 32 guards were taken out one at a time. 27 made a test fail, and for the other five there is a test now.

**Known then:** the reasons that a line gives speak of a yes, and `good_until` says how long one can come. Until 33e-1d there is no way to give one, which the connection itself says.

## Result of 33e-1c

**There is:** what has to hold before a yes gets a route, in the store and the program. No route is new. Who waits, the yes to a whole preview and the yes by name are 33e-1d.

**Decided here** (the first five by the lead)

- **An app can have one address for all its customers,** and then the token says whose accounts are meant. Whether anybody outside the organization uses the same ones Hallkeep does not look for: of what other organizations have connected nothing is asked, and nothing depends on it, not the answer, not its words and not how long it takes (ADR 0002).
- **A person says it, of each connection:** "This workspace is this organization's alone." Until then (`own_workspace`, 0087) whoever loses the app is asked about, with a yes to turning the account off and none to deleting it (`StillUsed::Perhaps`). Once it is said, their account is closed as the app closes accounts, within the day's limit of deletions, and that goes for whoever waited for nothing else. An account that was turned off by a yes before is not deleted by it.
- **It is said of one address and one token.** With another token, path or host, or when the app is connected again, nobody has said it. A trigger sees to that (0087), so it holds also while an older version of the program still runs beside a new one.
- **It does not go for** whoever has the same app through another organization or as a customer, or has another app of the organization at the same place: their account stays. Nor for an account that has an address which the app was told of somebody else (`StillUsed::Unsure`): that is asked about as before.
- **Known and borne:** somebody outside the organization can come into the workspace after it was said, and Hallkeep cannot say so, since that would tell who is where. Whoever says it wrongly has the token of that workspace, with which they could close every account in it anyway.
- **Nobody can say it yet.** Its route is the first thing in 33e-1d, with the role that a yes to a whole preview takes, how many accounts are closed by it, and the words beside it: "Accounts of whoever loses this app here are then turned off or deleted without asking, also if somebody outside this organization uses them." The connection shows that it is not said yet, and how many wait.
- **The question says only what is so:** "Hallkeep cannot see whether this account is still used. Look in the app whether anybody still works with it." (`may_still_be_used`).
- **An admin who is asked and does not know** looks in the app whether anybody still works with the account. If that does not tell either, they have it turned off: that can be undone in the app, and whoever misses it will say so. Leaving it is right only for somebody who is known to use it.
- **What is known of accounts belongs to a place, and not to a host.** With another path all of it is forgotten, as with another host, and the accounts at the old one stay as they are, which the answer says. The token is the host's as before, so it is kept.
- **An account that has nothing of theirs in it is closed by no yes.** After an app was connected anew, an old id can be a stranger's at the new place. Something of theirs is our id, a name that the app was told, or the address that the organization shows for them.
- **No question outlives what was done in the app.** With the look of each night everybody who waits is looked at once more. Until then the question stays. What the app refused is tried again for those who should have no account, and for nobody else.
- **While somebody here is asked whether an account is theirs, no yes to the question of whoever left deletes it.**
- **Where several accounts are in question it is not known whether somebody uses them** (`Waiting::used` is none), which is not the same as nobody.
- **Each line of a preview that asks says why,** and says too when somebody still uses the account, whether it would be turned off, deleted or closed by hand.

**Tried:** 13 guards of the rule about workspaces were taken out one at a time. 8 made a test fail, for four there is a test now, and one did nothing and is gone. Of the 19 of what else is here, 16 made a test fail; for two there is a test now, and one did nothing and is gone. With 50,000 accounts known, whoever has the app at another organization too is answered about as fast as whoever has not (6.7 and 6.8 ms, a debug build).

**Known**

- A stranger's account with an old number is asked about for as long as it is open, or until somebody says that it is not theirs (33e-1d, second half).
- Where it cannot be told whether an account is still used, a yes can still give it to somebody else here. Whoever is asked is told to look first (33e-1d).
- A yes to the question of whoever left can turn off an account that somebody here is asked about. That can be undone in the app.

## Result of 33e-1d, first half

**There is:** four routes at `/apps/{app}/provisioning`. POST `/workspace` says whose the workspace is, or takes that back. GET `/waiting` lists whose accounts wait for a person, and POST `/waiting/yes` says yes to some of them by name. POST `/preview/{preview}/yes` says yes to a whole preview, or to its deletions. All of them take `manage_apps`. The console and the command have none of it yet (33g-1, 33e-2).

**Decided here**

- **Whoever says whose the workspace is sends the number that they have read** (`closed_when_said`), and with another number nothing is said (`question_outdated`). It counts whoever waits for nothing else, and nobody whose account somebody has already said yes to turning off, since that one is not deleted by it. It says "up to", since whoever has the app elsewhere is among them and keeps their account.
- **An agent's word on it always waits for a person,** as with a whole preview, also where agents do everything else at once. The person reads the same sentence, and the number.
- **It can be taken back,** and then no yes from before counts any more, since each was given to accounts that were thought to be nobody else's. That another token or address took it back is in the log with that change.
- **A yes to turning off stays one.** Where it was given before the word on the workspace and is done after it, the account is turned off, and not deleted, also in an app that deletes. Where the app refuses it, or is away for a day, or somebody turns the account on again there, a person is asked whether it is deleted, and nothing is deleted without that yes. So it is kept beside the account (`only_off`, 0091) how much the last yes was to, and not in the yes, which is over by then. It is forgotten with the next yes, and when they have the app again.
- **What a yes would mean** (`answer`) is null wherever no yes is taken, and then the reason says what is to be done in the app, and nothing of a yes.
- **The reason that is a question's own comes before the general one,** that Hallkeep cannot see whether the account is still used. Before both come that somebody still uses it, and that it can be somebody else's. Where an account goes to somebody else here, it is said to look first whether anybody still works with it.
- **Who may say it** is the lowest role that reaches everybody whom the question names (`needs_role`), also as they were when they left. An admin who cannot reads whom to ask.
- **An agent sees who waits and what a yes would mean,** and nothing that the app says. It can send a yes with `read`, which a person then allows, and is shown the account.
- **A file has none of the four** (`LEFT_OUT`): each is a yes to what somebody has read, once.

**Tried:** 15 guards of the word on a workspace and of who waits were taken out one at a time. 12 made a test fail, and for three there is a test now. Seven of how much a yes was to: each made one fail.

**Known**

- The report on somebody who leaves does not say yet that their account was turned off and stays, where the app deletes. That comes with 33f.

## Result of 33e-1d, second half

**There is:** POST `/apps/{app}/provisioning/waiting/not-theirs` with `person` and `read`. Somebody says of the one account in a question that it is not this person's. The question is over, nothing is done in the app, and the log has who said it.

**Decided here**

- **It is offered wherever the question names one account** (`may_say_not_theirs`), also where no yes is taken, and also while somebody still uses the account: it takes nothing from them. A question about several accounts has no such answer.
- **It takes the role that a yes to the same question takes,** and is said of the question as it was read. An agent's word waits for a person.
- **What pointed to them then is kept with it** (`not_theirs`, migration 0088): our id, and each address and name of theirs in the account. The hourly look, the list of each night and the preview ask anew only when something else points to them. Then a person is always asked, also where it is our id, which otherwise needs no word.
- **The account counts as known for them no more,** and is not closed when they leave. Whose it was stays known (`accounts_once_known`), so they are named when it goes to somebody else.
- **As long as it has their address, no other one is made for them.** An app would refuse the second one, or have two with one address. The preview counts them under a kind of their own, `address_taken`, and says what to do.
- **A later yes takes it back,** by name or to a whole preview. So does an account that the app has just made for them with the same id.
- **It goes with the connection:** at another place the same id can be another account.
- **A preview from before is old for a yes that covers such an account.** Each line keeps what was said of that person's accounts when it was worked out. When that is no longer the same, the yes to its part is refused and the app is read again. Whoever only waited is not asked the same again by it. A line of a later preview says that somebody had said so (`said_not_theirs`), since a yes to it takes that back.
- **The word on a workspace goes as far as the role of whoever says it.** After an admin's word a person is still asked about the account of an owner, or of somebody who was one when they left (`said_by_owner`, in 0088 too). `closed_when_said` counts for whoever reads it, and `waiting_for_owner` says how many wait for an owner, also in the answer to the word. An owner can say it on top, with how many that closes, and until then a note says that it does not count for owners.
- **What an app calls somebody by an address is named among what stays of them** after their name is taken out, also where it is only the id of an account that is not theirs, or that was theirs once.
- **What the app shows at the last read before an account is deleted counts.** Where it went to somebody else after the yes, it stays and a person is asked anew.
- **A token goes with its address, or with the version that was read.** Alone it is refused, and the refusal names the address that is kept.
- **It outlasts their name.** Once somebody's name is taken out, the word stays, without the addresses and names that are not kept as theirs anyway. Without it an account with our id would count as theirs again, and be closed.
- **A connection that was changed since it was read is not tried** (`version_old`). Before, that was seen only when it was saved.
- **A preview says when its deletions had their yes** (`deletions_agreed_at`), which is a yes of its own.
- **What a yes would mean is said right after the first yes to a preview.** The preview's own word on who should have an account counts until somebody has been looked at.
- **Whoever allows an agent's word on a workspace reads that nothing brings back what is deleted,** where the app deletes (`provisioning.deletes` in the log, in the place of `provisioning.closes`).

**The words for the console and the command (33g, 33e-2):**

- The answer: "It is not theirs". Before it is sent: "Nothing is done in {app}. The account stays there as it is, also when {person} leaves. You are asked again only when something else in it points to {person}."
- Where it has their address, besides: "No other account is made for {person} as long as this one has their address."
- The kind `address_taken`: "Their address is taken by an account that is not theirs". What to do: "Give the account its own address in {app}, or {person} another one here."
- Whoever may not say it reads whose role it takes (`needs_role`), as with a yes.

**Tried:** 21 guards were taken out one at a time. 16 made a test fail, for four there is a test now, and one did nothing and is gone.

**Known**

- When our id newly appears in such an account, the reason says that nothing but an address leads to it.
- An app that gives the id out again for an account with the same address of theirs is not asked about.
- Of more than 50 such accounts of one person, the first are asked about again.
- An account that goes to somebody else in the app after the last read, right as it is deleted, is still deleted.

## Result of 33g-1

**There is:** the section "Accounts in Notion" on an app's page, after "Who can use it", for whoever may manage apps (`console/src/apps/provisioning/`). An app is connected there, its accounts are read, what would be done stands there in numbers that open, and one yes does it. A stopped app says why and takes a new token.

**Decided here**

- **A token never goes without the address that is on the screen.** With an old `If-Match` and a token alone, `PATCH /apps/{app}/provisioning` tried the token at the address that is saved now, and compared the version after that. So it reached an address that somebody else had just saved (seen with a stand-in). The console sends both. The route itself is not mended here.
- **A token that was typed for one address is not sent for another.** When somebody else saved an address meanwhile, the token is typed again.
- **Up to ten people and accounts stand there by name from the start.** Of more, each number is closed and is read when it is opened, 50 at once.
- **The tick comes before the yes only where accounts are turned off.** Accounts that are deleted without another word (`delete_at_once`) have their own line, which says how many go in a day and that some of them may have to wait for a yes.
- **A look that nobody asked for is no question** once the accounts are looked after. The page shows it as what Hallkeep found by itself (33g-3).
- **A new account is shown without a list of what it gets** where that is only the name and the address on the same line. Our own id is not shown.
- **That no account is closed yet is said** before "Set it up" and for as long as nobody has said that the workspace is this organization's alone.
- **Another address says first what it forgets.** While another address stands in the form and accounts are known, the page says that those stay in the app and that nothing here closes them any more. The API says it once, in the answer to the change. The page keeps that sentence, also when it is loaded again, until "I have read this" is pressed. It is kept in the browser where it was changed, so nobody else sees it.
- **What the app refused is not called a question.** It has the app's reason (`trouble`), and whoever got no account is not counted among those looked after, though the API's `known` counts them. Where more wait than one page of the list, the page says only what it has read ("At least").
- **The page asks again** every 2 seconds while a list is read and every 5 while something is being done, and only while it is looked at.

**Known**

- What needs somebody's word, and the yes to deleting, are 33g-2's. The preview says that a yes to the rest does not cover them, and names no place where they are answered.
- The section asks for itself on each app's page, one request for whoever may manage apps, since the app's own answer has no word on provisioning.
- Of what the paper wants from templates nothing is shown: `/templates` gives neither `needs` nor `habits`.
- A preview does not say whether its deletions have had their yes. 33g-2 needs that.
- The numbers of an organization with 3,000 people were given by the test in place of the program. No app that really exists was connected.

## Result of 33g-2

**There is,** in the same section of an app's page: the questions, one at a time and the oldest first, with who it is here and what the app says beside each other; those alike in one yes; who may say it, where the reader may not; the yes to deletions; and the word on whose the workspace is, with taking it back.

**Decided here**

- **A question stays where it is until something is pressed.** Whoever looks in the app and comes back presses at once, and by then the list may have been read again: the yes would be to another account. When it is answered or has changed meanwhile, that is said, and there is no yes any more.
- **A press counts for what was there before it.** What takes the place of a question that was answered takes no press for half a second after it came into view, and none that began before that: the second click of a double click said yes to the next one (`use-pressed-anew.ts`).
- **The dialog on deleting names the accounts,** the first ten of them, and belongs to the preview that it was opened on. When the accounts are read again it closes, and the page says that nothing was deleted by it. The names are read before the yes can be pressed.
- **A preview that is read is not replaced by the next one by itself.** The page says that the accounts were read again, and shows the new one after a press, with nothing ticked. The older one is gone from the API, so its numbers go from the page too.
- **An account that fits two people** ("This account fits both Kim and Robin. Is it Kim's?") is only said to be known as somebody's where the API's reason is that (`somebody_elses`).
- **Of an account that goes from somebody or something else to them,** the API marks no address. The page marks each that is not the one that they have here, and says whose it is where it is that of whoever had the account. So an address of theirs from before is marked too.
- **Those alike** have the same answer and the same reason, name nobody else and close nothing. None is ticked. Up to 100 go in one yes, which is what the API takes.
- **What the app has refused is none of the questions,** and is not counted among them. It stands above them with the app's reason. Where the first 100 that wait are all refused, a button looks further on.
- **Whose the workspace is** is said in one place: that no account is closed by itself yet, and under it the button that changes it.
- **Deletions take one press also where nothing else is to be done.** That is so of an app that is looked after, when more lose it in a day than are deleted without a word. The API wants the yes to the rest first, so the press sends both. Each stands among the questions as well.
- **The number of accounts that the word on the workspace closes** stands in the dialog. When it is another one by the time of the press, nothing is said, and the new number stands there.
- **The owners are named** where all people came with one read (200). Of more the role alone is said, since `/people` cannot be asked for owners.

**Known**

- While who has the app goes on changing, an account that was to be deleted can be only turned off, and somebody is asked about it (`is_never_the_same`). So several who leave at once can bring more questions than the limit of a day alone would.
- A double click on what opens a dialog can land on a button of that dialog. That is so of all dialogs of the console, and is not mended here.

**Not checked:** a real app; a screen reader; a question that takes an account from somebody else here, or gives one of somebody who has left, in a browser (their words are tested by themselves); a yes with a sign-in older than 15 minutes.

## Result of 33e-2

**There is:** `hallkeep provisioning`, with `show`, `connect`, `change`, `remove`, `preview`, `lines`, `agree`, `workspace`, `waiting` and `answer`, each with `--json`. No route and no text of the API is new. Where the API names a request, the command names its own.

**Decided here**

- **The token is asked for at the terminal, without showing it, or read by `--token-file`, also from standard input.** No flag takes it.
- **What closes or deletes is said first, and nothing is done.** `remove`, `agree`, `answer` and `workspace --own` without `--yes` (or `--closes`) print the count and the command that does it. `agree --yes` takes the id of the preview that was read, and `answer --yes` each person with the print of their question, so a yes is never to something that nobody saw.
- **The command is an agent's, always,** since it has a key. It is shown no account: who, what kind and what a yes would mean, and the line "What the app says of an account is shown to people, and to no key". Its yes to a preview or to an account, and whose a workspace is, wait for a person.
- **The command does not wait for what a yes leads to.** `preview` waits up to a minute for the app's list, since its numbers are what was asked for.

**After its reading**

- **A token with a secret of Hallkeep's own in it is refused** before anything is sent, such as a key from the file that keeps it.
- **A new token says where it goes:** `change` with `--new-token` or `--token-file` takes `--address`, or `--if-version`, and else names the address that is kept, before it asks for the token.
- **The deletions are offered after the other yes only.** `agree --deletions` before it says so. Once their yes is said, `preview` offers them no more: that reads `deletions_agreed_at`.
- At the prompt, an empty line is not the end, and whatever is typed after the line is thrown away.

**Tried:** the command test runs connect to remove against an app on this machine, with a person allowing what waits. The prompt for the token was tried in a terminal: nothing shown, 3,000 bytes whole, Ctrl-C gives up, and the terminal is as it was.

**Known**

- A `lines` or `waiting` list says no reason why somebody is asked about: the API keeps that with the account, and gives a key neither. A person who allows a key's yes is shown the account.

## Result of 33g-2b

**There is:** "It is not theirs" beside the yes, in every question about one account, whether or not it takes a yes. A dialog says before what comes of it. The preview has the line "1 person's address is taken by an account that is not theirs", with what to do. A yes to deletions stands there with its time, also for whoever comes later, and no second one is offered.

**Decided here**

- **The dialog names the address** only where the account has the address that this person has here, and they are to have one: else nothing hinders another account.
- **Of whoever has lost the app** it says that the account stays though they have lost it. "Also when they leave" would be late.
- **A dialog where nothing is lost says "What comes of it"** (`isLoss` of `Confirm`). The one on whose the workspace is has it too.
- **Whose role it takes** is said also of a question without a yes, since "It is not theirs" takes the same role.
- **The log calls an answer an answer:** "A question about someone's account in an app was answered", since it is no yes any more in each case.
- **The dialog is about the account that it was opened on.** When that is not what is asked any more, it closes, and the page says that nothing was said of the account. The next question does not come into it.
- **A second click counts for it as for a yes:** where the next question takes the place of the last, its button opens nothing for half a second.
- **In an account that goes from another system or person to somebody,** an address is called "not Kim's address here", and no more "not known as Kim's". The API says of such a question nothing about any address, also not which was theirs before.
- **An admin's word on the workspace leaves out the accounts of owners.** The dialog says so to whoever is no owner, with how many wait now. Afterwards the page says that it was not an owner who said so, with how many wait, and an owner can say it on top there, after reading how many that closes.
- **What somebody had said of an account stands on its line of a preview:** "Somebody had said that this is not Ana Duarte's account", and that a yes takes it back where one is asked for. The dialog that deletes says it by the name too. A yes to a long preview does not say how many there are: they stand in the numbers that open.

**Known**

- What the app has refused is none of the questions, so "It is not theirs" is not offered there, though the API takes it.
- The page has no way back from "It is not theirs". A later yes takes it back only when the question comes again.

## Result of 33g-3

**There is:** what the look of each night found, with the lines that open and no yes; "Advanced" at the end of the section, with the address and a new token, what closing is, "Put right each night what differs", and how the app differs from most; "Stop looking after the accounts", which says before what stays open; and a sentence on the accounts in the question before the app is turned off.

**Decided here**

- **What a night found takes no yes.** It is hours old by day. "See what differs now" reads the accounts again, and that takes one. What waits for somebody's word is not counted again there, since it stands above.
- **A warning stands at "Delete it for good" as soon as it is chosen,** with how many go in a day, and not in a question after "Save": nothing is deleted by saving.
- **Before it is saved, the page says when a change takes back each yes that is not done yet.** That is so for all of them but what nights do.
- **`ways.groups` is not shown,** since nothing uses it yet.
- **Ending it is said from what the page sees,** and not from the answer: so also when somebody else ended it, or the answer to the yes was lost. It stays until somebody has read it.
- **Turning the app off changes nothing for the accounts,** and the question before it says so. What goes with removing the app stood there already.
- **A dialog that goes away after its yes got no answer** does not say that nothing was done, but that nobody knows (`onGone` of `Confirm`).
- **The yes of a question takes only a press that began after the question was in view for half a second** (first round), and shows until then that it takes none. On a narrow screen it lies where the button was that opened it, so a double click said yes to "Stop looking after the accounts" and to deleting three accounts. That is in `Confirm`, for every question of the console, and in `SecretOnce`, where a second press took away a secret that nobody had saved.
- **When a line goes from a list, no button in it takes a press for half a second** (`RestingList`, under `Lines`; `33g-lines`). The next line moves up under the pointer: two presses on "Take access away" at one person took the next one's too, and where the app deletes accounts, theirs was gone for good. It is so for the people of an app and of a group, for whoever can be put in or let in, for the groups of a person, for the links of new people, for the requests on Home and for the apps of a certificate. All lines wait, also those that did not move, and so they do when the page has just opened. Whoever goes down a list with a press each second is not held up. Nor does scrolling make a list wait, also where it sticks beside another one; a line that comes above the page, as when somebody is offline, does. The addresses in a form that is not saved yet do not wait: nothing is lost by them.

**Left out,** since 33f has it: what waits, on Home, and the report on somebody who leaves.

**Known**

- "Close them first" is a sentence and no button: the API has nothing that closes all accounts of an app.
- What the templates know of an app (`needs`, `habits`) is not shown, since `/templates` does not give it.
- When the app stops while somebody types a new token under "Advanced", the form moves to the top, and the token has to be typed again. The page says so.
- The page cannot tell a look at night from one that whoever runs the machine asked for there. It says "by itself" of both.

## Result of 33e-3

**There is:** the table `[apps.NAME.provisioning]` in a file, with `address`, `closing`, `puts_right` and the eight ways beside them. A plan shows what changes in it, an apply does it as the API's change does, and an export writes it for each app that is connected.

**Decided here**

- **A file connects no app and moves none.** Either takes the app's token, which goes into no file and no plan. Where the app is not connected (`app_not_provisioned`), or connected at another address, the plan as a whole is refused at that line and says what to do. The order for a new installation stands in the guide: apply without the table, connect the app, apply with it.
- **The address is held against the one of the connection letter by letter.** It is there so that a file for one place changes nothing at another.
- **What is not said stays,** and a missing table changes nothing, with `--allow-remove` too.
- **The yeses are not in a file:** whose the workspace is, a preview, who waits, and what is not theirs. Each is said by somebody who has looked.
- **An agent's plan waits for a person where the same change by itself does,** decided at the same place.
- **A plan that begins to delete accounts says so** in a note (`accounts_deleted`).
- **A `token` in the table is refused without showing it** (`secret_in_file`).
- **An export that is read back changes nothing.** It has no token, and a line beside the table says where that is given.

**Known**

- A preview by hand that somebody is looking at is gone after a plan that changes the connection, as after the API's change.

- "It is not theirs" is the second half.

## Result of 33f

**There is:** the report on somebody who leaves says of each app what became of their account there (`account`: `closed`, `being_closed`, `waits_for_person`, `not_sure`, `none_known`, `stays`, or `by_hand` where Hallkeep does nothing in the app), when it was seen closed, what else there is to know (`account_notes`), and the account that the app has, to a person who may manage apps. The log has what the app took about an account (`account_written`: made, changed, turned off, deleted). GET `/provisioning` lists the apps in which something waits or of which nothing is asked any more, POST `/apps/{app}/provisioning/again` tries again what was refused or given up, and the console's Home says both.

**Decided here**

- **"Closed" takes a reading that showed it:** nobody is to have one, nothing waits, the reading is the one that was wanted last, and nothing open was found. Everything else that is not clearly something else is "look in the app".
- **What was closed stays said** when the app is read again and shows nothing: that is kept beside what was seen.
- **"Stays" is one word and one sentence** for a customer and for another organization.
- **Of an account that was turned off where the app deletes** the report says so whatever it shows now, when the last yes was to turning it off and no more.
- **Two accounts of one person** are counted as they leave, and the report goes on saying it.
- **A line of the report is there to tick** only where somebody has something to do: not where Hallkeep has done it, is doing it, or waits for a yes.
- **The accounts are read with what else ends,** in one statement, so the end asks a database that is far away no more than before. Where that half cannot be read, the report says that the accounts were not read.
- **Trying again is no yes:** it wants the same accounts looked at anew. What takes a yes is asked again, also where one was said and the app then refused: a refusal has no answer.
- **The log says turned off or deleted only where the app was read after and showed it.** An app can say yes and do nothing.
- **Before somebody leaves** the report cannot say for certain that an account will be closed, since they may have the app by another way: it says "if they then have the app by no other way". Where nobody has said whose the workspace at the app is, it says that somebody will be asked.

**Left out**

- The command has the report's words and no way to try again: `hallkeep provisioning` is 33e-2's.
- The link from Home leads to the app's page, whose section on accounts is 33g's.

**Known**

- The log entry is written after the app has answered. A program that is stopped between the two leaves the change without one, and so does a closing after which the app could not be read: the reading that shows it later writes nothing. Since "Looks, and what the log says" (below) the log has what was asked for, written before it goes out.
- The API's sentence for whoever waits names a request (`GET .../provisioning/waiting`), which the command has no words for until 33e-2's commands and this are in one.

### Joining the report on leaving with what came after it

The report before a membership ends says that somebody is asked also of an owner where somebody else than an owner has said whose the workspace is. The command has `provisioning again`, names `waiting` where a note names the request, says of a line that somebody had said the account is not theirs, and offers an owner the word on a workspace for as long as only theirs is missing. It has no command for saying that an account is not theirs.

## Result of "Looks, and what the log says"

**There is**

- **Before accounts are deleted, whatever somebody had said is not theirs stands first** in each list of a preview, and the numbers of them come from the API (`said_not_theirs`): the question names up to ten and counts the rest, also where the page has read only the first 200 lines. The command says both, and the list of who waits marks them.
- **A look that was given up says when and why** (`ended` beside `last`), for seven days or until a newer one. The page has it above what it showed before, and the command says it.
- **Who asks again is looked after within a minute:** a look that waits to be tried again has its next try brought forward, also where the app does not answer and everything for it waits.
- **Whoever allows an agent's yes reads of whom somebody had said that the account is not theirs,** for a preview (ten by name, the rest counted) and for one account, on the page and in the answer that the agent gets for them. It is in the log entry of the yes too. A request from before this that covers such an account is shown anew before it takes a yes.
- **An owner's word on top of an admin's has a sentence of its own** in the log and where it waits for an approval: from then on it counts for the accounts of owners as well. The entry is the same change, from `true` to `true`.
- **The note `accounts_deleted` of a plan says its condition:** where nobody has said that an app's workspace is this organization's alone, somebody is asked about each account first.
- **The log has what goes out before it goes** (`account_write_sent`: made, changed, turned off), and `account_written` after as before. A deletion has had its own since 33d.
- **Somebody whose address is not shown any more keeps the account as it was,** and it stands in their line of the preview. It was listed as an account that is not theirs.

**Decided here**

- **Asking again brings one try forward and resets nothing:** at most once a minute, which is how often an app that is silent is asked anything new. The pauses after it are as long as they would have been, and its tries count towards giving up. A look asked for right after one that was given up waits for what is left of that minute. One that is due within three minutes is left alone, since it may be under way, and the time that an app asked to be left alone for goes by first; until then the page goes on saying why it waits. Where the look of the night waits for the same app, a silent app is tried for one of the two at a time: an ask brings that try forward whichever it is for, changes nothing of the look of the night, and the page says why it came to nothing.
- **What is asked for again and was not taken is one entry in a day,** and not one for each try. Once the app has taken something, the next is another.
- **An entry that cannot be written stops the request,** as with deletions. It is written before it is noted that an account may have been made, so nobody's is said to come where nothing went out.

**Known**

- A preview from before this is not put in order; its numbers are right. It takes a yes for an hour at most.
- Each change in an app is two entries in the log now.
