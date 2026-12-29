# 40. What the tickets of stage 5 share

**Outcome:** 41 to 46 can be built side by side. From here Hallkeep also signs in the customers of an app, who are strangers, many, and not to be trusted.

**Owns:** what its three parts below name. Decided on 2026-12-28: it does not wait for stage 4, since what is left there touches neither who gets in nor the walls. It is built in three pull requests, each of which can go to `main` alone.

## The shape (2026-12-27, a proposal, by reading alone)

Nothing here is built or tried. **(Owner)** marks what is the owner's to choose; the proposal beside it is what gets built if nobody says otherwise.

**One idea carries it.** A customer is an organization like any other, with walls of its own. The maker of an app gets no way into it but one narrow door, and nothing that the maker sets up is believed there unless the program itself can check it.

### Where today's rules give way

| Today | In stage 5 |
|---|---|
| Only `setup` and the operator make an organization | So does a sign-up, and an app's key. A scope of its own (`new_customer`) makes the organization, its roles, the opening of that one app, and the first owner or an invitation for one. The operator's way (`people.rs`, with its link) is the pattern |
| An app opens to another organization by an offer and a yes | For one that is made in the same step, making it is the yes. For all others nothing changes |
| An agent acts in its own organization alone | An app's key may act for a customer by **a fourth door**, `decide_for_customer(key, app, organization)`. It gives an `ActingForApp`, which is no `Acting`, so nothing that exists takes it by mistake |
| The owner of an app does not see who has access elsewhere (ADR 0002) | It sees that for organizations made for this app, and for no others. The customer reads so when it joins |
| An outside login proves something for one organization (ADR 0007) | **Still for its own alone, with one exception:** Google and GitHub, whose addresses are fixed in the program, can be opened to the customers of an app, and each customer can refuse. A login with an address that somebody typed can never be opened: whoever runs that server could sign in as anybody at every customer |
| The page of a sign-in loads no pictures (ADR 0008) | `img-src 'self'`, and the colour as a small stylesheet at an address of ours. Still nothing inline |

### What does not give way

- **One issuer and one passkey domain.** A maker's own address for signing in is not in the first version.
- **`decide_access` is the only way in,** also after a sign-up. Signing up writes a membership and access, and then the usual question is asked.
- **No admin, no maker and no key of an app resets how somebody signs in,** or writes an address that counts. A customer that lost its last owner is helped by the operator, never by the maker.
- **The id that an app gets for a person** stays one for each organization that owns apps. Two makers cannot compare people.
- **An address is proven by a letter of Hallkeep's own mail server.** Not by a maker's mail server, and not by what Google says of it.
- **Nobody learns whether an address is known** (R13, R43): not a stranger who signs up, not a maker who invites.

### What each needs

| | Tables and columns | Walls | Refused, each with a test |
|---|---|---|---|
| **41** sign-up | `sign_ups` (app, on or off, which organization or a new one for each, waits for a yes, allowed domains, terms and privacy addresses); `begun_sign_ups` (browser, address, sealed code, a day at most); `agreed` (person, app, which text, when) | The app's owner writes the first. A stranger reads it by `find_app`. The second belongs to a browser, as `email_codes` does | A sign-up where it is off; into the organization that owns the app; a role inside Hallkeep by it; a code from another browser; a different page, time or status for an address that is known |
| **42** customers | On `app_organizations`: whether the customer was made for the app, the maker's own id for it, unique for each app. `domains` (organization, domain, record to set, proven when, looked at last). `last_chosen` (person, app, organization). On `organizations`: `ended_at` | The maker reads and writes only its own opening. `last_chosen` is the person's alone. No organization learns that another proved the same domain | Every route with an app's key at a customer, held against one table; at an organization not made for it; after the customer closed the app; changing rules, sign-in methods, owners or agents there; joining by a domain that is not proven any more |
| **43** look | `looks` (organization, and an app or none): title, line, colour, addresses for help, terms and privacy. `pictures` (hash, PNG). `organizations.look`, which nothing uses, goes | Written by the owner of the app. Read by `find_app` with the app, and never as a list | A picture that is broken, huge or something else; SVG; a colour that cannot be read; an address that is not `https`; a page without the line that says whose sign-in this is |
| **44** outside logins | On `outside_logins`, which 40-1 made: kind, settings, its own return address, unique; whether its second step is trusted. The secret, sealed for its row, in a table of its own. Each column is put on a side, as one that ends what the login proved when it changes, or one that does not; `outside_people` (login, subject, person); `outside_begun` (browser, sealed, ten minutes); `outside_login_organizations` (which customers take it). `session_proofs` says which login since 40-1 | Settings are the organization's, and nobody who comes by the login reads them. Its people see only that an edition stands (`outside_editions`). `outside_people` is the person's, found under a purpose of its own by login and subject | What 44 lists, and: a login of one organization that counts at another; opening one whose address was typed; linking without the person's own sign-in; adding a passkey with an outside login alone |
| **45** SAML in | `outside_logins` with another kind, the certificates of the customer's server; `saml_seen` (assertion, until when); the answer that was checked and waits for its browser (random value, request, minutes) | As 44 | What 45 lists |
| **46** library | none | none | A token for another app, another issuer or another organization than the one asked for |

### Choices, with a proposal

1. **Consumers without a business** go into one organization that is made for them, with a click ("Customers of Notes"). Never into the one that owns the app: strangers would stand among colleagues, could take a colleague's name, and could ask for access to every app.
2. **The short name of a customer is made by the server** at sign-up, and its owner may change it later. Short names are public and unique, so a chosen one would tell any stranger which businesses are customers here.
3. **(Owner) How customers sign in at first:** with a passkey or a code by mail, and no second step. That is lighter than for a company's own people, who need a passkey, or a password with a second step. The customer's owner can ask for more. One organization's lighter rules open nothing elsewhere, as today.
4. **(Owner) Who signs up with Google types one code from a letter, once.** Others do not ask for that step. Without it the person has no proven address for the app, and no way of their own back in when they lose their way into Google.
5. **(Owner) What an app's key may do at a customer made for it:** see its title and who has access to this app; invite people as plain members; give and take access to this app and roles in it. Not: rules, sign-in methods, roles inside Hallkeep, other apps, the log. It invites the first owner, and nobody as owner after that.
6. **Outside people are known for each login,** and not once for all of Google. 44a gives the same `Outsider` everywhere, but the table does not join them: whoever comes by a second organization's Google proves once that they are here already. So no organization's login touches what hangs on another's.
7. **`organization` in an app's request** becomes the `through` that `decide_access` takes today. Whoever does not belong there gets the usual refusal. What was chosen last stands first on the page that asks and is not taken silently: ADR 0007 has the person asked, also when only one would do.
8. **Ending an organization:** its owner or the operator, never the maker. From that moment `ended_at` shuts it like an app that is off. An export is offered first, and a job removes what it had after 30 days. Some 55 columns in the migrations point at `organizations` and one of them removes by itself, so the job goes table by table, with a test that finds a new one.
9. **(Owner) A limit on new organizations:** ten for each person, and by network as for tries. The operator can change both.
10. **The browser and SAML (45):** the answer comes by a POST from the customer's site, and our cookies are `SameSite=Lax`, so the browser leaves them out. They stay `Lax`: the address takes the POST and checks it, keeps an answer that holds briefly under a random value, and sends the browser on with a 303 to a page of ours. There the cookie comes along, and the answer's request has to be the one that it names. [ADR 0010](../adr/0010-samael-reads-a-customers-signed-saml.md) has the steps and why.

### In what order

- **At once, touching nothing of others,** as 32a and 44a were: **41a** the list of throwaway domains (a sum for the browser was measured, and left out); **43a** cleaning pictures, and the shades of a colour in Rust against the same cases as `accentFor`; **45a** the decision on reading signed XML, by trying; **46a** the library over what 11 has: signing in and out, refreshing, checking a token.
- **Then 40, by one builder:** the proof that names its login, in `core` and the store; the scope `new_customer`; the fourth door with its table of what it may do; `ended_at`; an empty module for each ticket. **Two reviewers,** since it changes the decision and the walls. Each ticket brings its own tables, so 40's migration stays small.
- **Then side by side: 41, 42, 43 and 44.** They meet in one place, the function by which somebody joins at sign-up. 40 writes it, 41 and 44 call it, and 42 adds the new organization to it.
- **Last: 45** after 44, and **46b**, the example with two customers, after 41 and 42.
- **Before a real maker uses it:** the sweep of the log at 5,000 organizations (40c), since every customer is one more.

### Left out of the first version

A maker's own address for signing in. A second language (43 asks for it; it touches every page and every test of words, so it should be a ticket of its own). Letters through a maker's mail server at sign-up. Phone numbers. Merging two people into one. Extra fields at sign-up. Billing. Customers' own provisioning over SCIM into Hallkeep. A captcha: there is a place to plug one in, and none is shipped.

### Not known

Whether `samael` can be trusted to read: 45a says yes, with two additions of ours (ADR 0010). What the page of a sign-in costs with a picture and a second stylesheet. Whether 100,000 organizations are still quick: 40a had 5,000. Whether opening Google to customers holds against a maker who uses the same client ID and secret on a site of its own: the state, the nonce, PKCE and the return address should each stop that, and whoever attacks 44 has to try it.

## In parts (decided 2026-12-28)

Two reviewers for each. Every ticket after it brings its own tables, so nothing is made here that nobody uses yet, but for the row of an outside login that a proof is held against.

| | What | Migration, refusal |
|---|---|---|
| **40-1 A proof names its login** | `session_proofs` says which outside login proved something, `core` and the store carry it, and `decide_access` counts it for that login's organization alone. The one exception, a login whose address is fixed in the program and that an organization has taken, is written as a type that nobody can fill yet. Every existing proof goes on. `outside_logins` is made here, with the edition of each login that is on (`outside_editions`): a proof is held against a row, so that nobody has to remember to take it away | 0048, R51 |
| **40-2 A customer of an app** | What says on `app_organizations` that a customer was made for the app; the scope `new_customer`, by which an organization, its roles, the opening of that one app and its first owner are made in one step; the function by which somebody joins at a sign-up, called by nobody yet; the fourth door, `decide_for_customer(key, app, organization)`, with one table of what it may do and a test that holds every route against it | 0049, R52 |
| **40-3 The end of an organization** | `ended_at` shuts it like an app that is off, at every door; its owner or the operator ends it, never a maker; the job that removes what it had after 30 days, table by table, with a test that finds a new table | 0050, R53 |

Not here any more, since others did it: the large database and its numbers (40a, 40c), throwaway domains (41a), pictures and shades (43a). "Build" below is older than this table; where they differ, the table is right.

### Result of 40-1 (2026-12-28)

A proof names its outside login and that login's **edition**, which is the login as it was set up then. Both are held against the login each time that a proof is read, so one that is removed, turned off or changed takes along what it proved, at that moment and for everybody. Refusal R51, and [ADR 0007](../adr/0007-one-issuer-and-one-access-decision.md) says why.

**What happens to a session whose only proof was that login:** it holds no sign-in any more. The next page asks the person to sign in, and what they showed of their own, or by another login, stays when there is any. An app is refused when it asks for its next token, or at the next request behind a front check, and the person signs in from the start. An app that checks tokens by itself goes on until the one it has runs out, five minutes at most. Apps are not told, as with changed rules. Turning the login on again, or undoing the change, brings nothing back.

**`outside_logins` is made here and not by 44.** A proof has to be held against a row, or whoever touches a login would have to clean up in the sessions of people whose scope they may not enter. It has only the id, the organization and when it was turned off. Nothing in the program writes it yet.

**How a proof is looked at without opening that row.** The row is the organization's alone. Beside it the database keeps `outside_editions`: one row for each login that is on, with its edition, its id and its organization, and nothing else. It is written with every change of the login, in the same statement. A proof is always read in the scope of its person, also for an app that asks for its next token or stands behind a front check. That scope sees the editions of the organizations that the person belongs to now, and `outside_login_stands` asks for one of them by its key.

**What another organization learns: nothing.** A login that is off, changed, gone or never there is the same to everybody but its own organization, namely no edition. Whoever is no member hears that they are none, whatever the login is (`nobody_else_learns_how_a_login_stands` compares every answer in every state with a login that never was, and the error for a row that names one). The time is that of looking up one key that is not there. For an organization that asks of somebody who came by another's login, a session in which that login does not count any more is like one that ran out.

**What it costs,** with 100,000 people and 5,000 organizations, before and after, in rows read:

| | Before | After, nobody came by one | After, with 3 proofs by outside logins in the session, or 1 in the sign-in to the app |
|---|---|---|---|
| `decide_access` | 588 | 588 | 597 |
| the same, somebody in 300 organizations | 13,869 | 13,869 | 13,878 |
| the same, an app of 2,000 organizations | 104 | 104 | 113 |
| refresh | 155 | 155 | 159 |
| front check | 1,144 | 1,144 | 1,151 |
| a session begins | 8 | 8 | 8 |

Three rows for each proof: itself, the edition and the one membership. With old counts, and in a database that was never counted, it adds as many (`decide_access` there: 198 before and after, 207 with such proofs). The first wall read all organizations of the person for each proof (906 rows more for somebody in 300), so it asks about the one now. The times went up and down by more than that with what else ran on the machine, so they say nothing.

**What 44 and 45 have to know**

- **Whatever they add to `outside_logins` counts as a change** and ends what the login proved: an address, the client ID, whose people come, whether its second step is trusted. The one list of what does not is the function `outside_login_harmless` in 0048, which a migration replaces. On it is `title`. `outside_logins::each_column_of_a_login_is_on_one_side` fails for a column that is on neither side.
- **The secret goes into a table of its own,** and not into `outside_logins`. A new one ends nothing then, without anybody having to list it, and nobody can show it by reading a login.
- **A key keeps the logins behind it** in `keys.outside_logins`: those of the organization by which its maker had come in that session, also when they had shown something of their own as well. One that is made with a key has those of that key, and of whoever said yes to it. An agent that somebody let in is found by any key it has or had, ended ones too, since a key that another admin renews or makes for it names no login. Keys go on when the login goes, so whoever turns it off has to be shown them. Changes in an organization are made one at a time, and each looks again at what the session of whoever makes it still holds, so none slips in between showing and ending. That holds for whoever turns the login off while holding the organization, as every change does.
- **The edition is read before the browser is sent off, or together with the settings that the answer is judged by,** and kept with what was begun. `start_session` and `step_up` refuse when it is another one by then (`SignInRefusal::OutsideLoginChanged`). An edition that is read afterwards would vouch for a login that nobody asked.
- **`JustShown` with the person's `MeansVersion` is needed here too.** Made from a plain `SignedInBy` it turns away everybody who ever took a passkey away.
- **Whoever turns off, changes or removes a login can shut out an organization that takes nothing else,** its owners too. R19 looks at the rules when they change, and not at this.
- **`Taken` gets its value from 44**, which then takes `NobodyYet` away. `outside_login_stands` has to learn of it as well: it lets a login count for its own organization alone.

### Result of 40-2 (2026-12-28)

A customer is made for an app in one step, somebody can sign up to one, and a key of the app reaches it by one door. No route, page or setting asks any of it yet. Refusal R52, and [ADR 0002](../adr/0002-everything-belongs-to-an-organization.md) says why.

**What says it:** `app_organizations.made_for_app` (0049). It can be written only in the scope `new_customer`, for an organization that the same transaction has made, and never changes. It goes with the row when the app is closed there.

**What is there to call,** all of it in the trait `Customers`:

- `make_customer(by, new)`, for whoever manages the app: the organization, its roles, the opening, and an invitation for its first owner. Whoever calls makes the id, since the letter has to name it.
- `sign_up(new)`, into a customer or for a new one. They become a plain member there, or the first owner of the new one, and have access to the app. After that `decide_access` is asked as always. `asked_at_sign_up` says before what somebody who is signed in is asked, as with an invitation.
- `decide_for_customer(key, app, customer)`, with `ForCustomer` as the one table of what it may do.

**Decided here**

- **A key has to name the app.** One that is good for everything is refused, whatever its role.
- **One answer** for an organization that is not there, was not made for the app, or has closed it. That the app is off is told only of a customer.
- **The rules of a new customer** are choice 3: a passkey or a code by mail, no second step (`Rules::of_new_customer`). Its short name is `customer-` and the last twelve digits of its id.
- **Signing up brings nobody back** whom an admin ended, or who left. Only an invitation does, and one that was made after that: what was open at their address ends with the membership. They are known by the address that the organization wrote down, since whoever belongs nowhere any more is somebody new with the next sign-up, and by the others that they had shown, while they belong nowhere and nobody has signed up with those since. So whoever has a second one can sign up with it for a customer of their own, and then with it here, as any stranger can.
- **An agent that makes a customer waits for a person's word,** whatever its key may do, while its organization has its agents wait. Letting people sign up waits always (41). The person sees the app, the customer and the address of its owner, and says yes to these alone. A key that names the app is refused the link of the first owner: with it, it could be that owner.
- **Letters:** each customer counts its own and begins at none, so customers that were made by hand or by a key count for the app's organization, as many a day as it may send letters. Those that signed up do not.
- **The log:** `organization_made` names the app and stands in both logs. `signed_up` stands in the customer's alone, so the app's organization does not read there who came.

**What 41 has to know**

- `sign_up` takes the digits that came back from the address of somebody new itself, since 41, and believes nobody that they did. The address of somebody who is signed in has to count as theirs already (`NotTheirAddress`).
- `IsKnown` is for whoever has shown the address, and for nobody else. `HasLeft` and `MemberAlready` likewise are for the person alone.
- Nothing here limits how many somebody makes: ten for each person, and how often a network may try, are 41's. So is what to say while an app takes no sign-ups, which `sign_up` answers with `NotOpen`.
- Everything runs with a stranger's time until they are known: 2 s for each statement.

**What 42 has to know**

- **What `decide_for_customer` says was true at one moment.** Whoever changes something at the customer asks again in the transaction that changes it, as `change` does for an `Acting`. There is no such function yet, since nothing would call it.
- Each route goes into `AT_A_CUSTOMER` in `crates/hallkeep/tests/api.rs`, with the line of the table that it asks. Every route that is not there is tried with an app's key at a customer, and has to say `organization_not_found`.
- The first owner has no access to the app by accepting the invitation: an invitation carries groups and no apps. They, or the app's key, give it.
- One address can be invited as the owner of many customers in a day. Only the number of customers is limited, not that of letters to one address.
- **The request that waits keeps the id of the customer to be made.** The yes is to that id, to its owner's address and to the app, and finds nothing the same with another one (`an_agent_opens_an_app_to_strangers_only_with_a_word`).

### Result of 40-3 (2026-12-28)

An organization can be ended, brought back for 30 days, and is removed after them. Refusal R53, migration 0050, and [ADR 0002](../adr/0002-everything-belongs-to-an-organization.md) says why.

**How to:** `POST /api/v1/organizations/{organization}/end` with its short name, for an owner who signed in within the last 15 minutes. `hallkeep end-organization NAME --yes` at the machine, `--take-back` for the way back, and without a name the list of those that have ended. There is no page in the console yet (42).

**What shuts it.** `organization_ends` holds a row for each end. Every transaction that enters an organization asks `refuse_ended_organization` first, and a change asks again once it holds the organization, so that one that waited for the end is not made. What is found before an organization is entered is left out by the walls. The few that may still go in say so by name: `in_one_that_may_have_ended`, for signing people out, telling apps and removing.

**What removes it.** `ending::TABLES` names every table with something of an organization, in the order in which rows can go. The program's upkeep takes 1,000 rows at a time and 2,000 portions at each go, and goes on at the next one. When a portion is over its 15 seconds the next is a tenth of it. For each member that goes Postgres looks for whoever they changed last, which has an index now (`memberships_changed_by`): without it 100,000 people were never removed. One with 100,000 people, 750 apps, 650,000 entries of the log and two million rows of sign-ins, in a database of 1,000,000 sessions, was gone after two goes, ten minutes apart, of under ten minutes and four. No portion took more than 6 seconds, and the last step, the organization's own row, took 2. Ending it took 14 seconds, nearly all for turning its apps off one by one. `scripts/large remove` does the same with 100,000 people and the sign-ins of 40,000: two goes of 108 and 234 seconds, no delete over 3. A reviewer removed one with 100,000 people and 918,513 sign-ins to apps, in tables that Postgres had never counted: two goes, 13 minutes on a busy machine, while 3,000 sign-ins and 5,000 changes went on elsewhere. None of them failed, the medians were some 110 and 30 ms, and the longest took 7.7 s, waiting for the disk. The time goes evenly to the twenty foreign keys that point to a member, each asked once for each by an index. In the tests `ending::one_with_many_people_is_removed_as_well` counts what is read, and `ending::whatever_points_to_what_goes_is_found_by_an_index` finds a foreign key that has none. `a_new_table_that_is_not_in_the_list_is_found` goes red for a table that points at `organizations`, or has a column whose name ends in `organization_id`, and is not named. Should one be forgotten all the same, the last step is refused by the foreign key, and nothing is half gone without a word: the upkeep writes the error each time.

**What it costs:** one more question for each transaction into an organization, by a key of an index. On the large database it takes 3 microseconds, and 8 with 2,000 organizations that have ended. Eight tables have no index that begins with the organization (`jobs`, `refresh_tokens`, `auth_codes`, `session_proofs`, `front_sessions`, `session_presence`, `app_organizations`, `kept_hosts`), so removing reads them whole, under 4 seconds for each with 40,000 people. The new walls also change what Postgres expects a look at a table to cost. With old counts the question for what goes for good with an app (`Tx::lost_with`) then read everybody here for each app; it looks up each person by id now, and a file with 1,000 people reads 3,270 rows whatever was counted. The first page of invitations read all groups for each invitation in the same way, 28,395 rows for 7,995, and is mended alike. And the walls ask of each organization by itself whether it has ended (`NOT EXISTS`): as one list of all that have (`NOT IN`), the first page of access among 40,000 people read 35 million rows in a database that had not counted yet, and 456,362 now.

**Whoever began anew elsewhere meanwhile.** Somebody who belonged only to the organization that ended belongs nowhere until it is back. If they sign up elsewhere with the same address and are not signed in, they are somebody new there, and the address leads to that one. So the command and the description of the route say it before the end. After `--take-back` the command looks for whom this may be so (`Store::who_may_be_two_people`): people of the organization with an address of which somebody else has shown since the end that they read the mail there. It names them, `--json` as `maybe_two_people`. When the look fails the organization is back all the same, `maybe_two_people` is null and `not_looked` says why. It tells of people elsewhere, so only the command asks it, in the scope of whoever is at the machine, and a test holds that. Among 100,000 people it took a quarter of a second.

It prints no command that moves an address, for nobody. An address that was only typed, for an invitation whose link was passed on, looks the same as one that was shown and lost: `verified_at` is empty in both. Whoever ran such a command would hand the address to somebody who never had it. The README says how to find out and what to do then, with what it costs. Both have to say yes, whoever reads the mail and the person here, each by a way of their own: whoever reads the mail could sign in as the person here afterwards, and the person here would get the address. What the look does not find: an address whose new holder has lost it since, and whatever comes about after it, since it looks once, as the organization comes back. And when the organization where they began anew has ended too, `vouch` changes nothing until that one is back.

**What later tickets have to know**

- **A new table with something of an organization** goes into `ending::TABLES` and gets the policies `removal_reads` and `removal_removes` in its own migration, whatever its number: 0050 makes them for the tables up to 0049 alone, by name, so that all databases end alike whichever ran first. 0067 makes them for what was on main with a higher number (`sign_ups`, 0052).
- **A new way in that finds an organization before it enters one** has to leave out those that have ended. `no_way_leads_into_an_organization_that_has_ended` tries each way there is now.

## Build

- **One migration:** sign-up settings of an app, tries and scores against fake sign-ups, look of an organization and of an app, outside logins with their sealed settings, outside identities (unique on login and their subject), the state of a sign-in that is away at another server, domains an organization has proven. Walls, policies, rows in the walking tests.
- **Types, events, permissions, traits, one module for each ticket.** Dependencies through `cargo deny`.
- **Numbers first:** 100,000 people, 5,000 organizations, 1,000,000 sessions made by a script that stays in the repository; the ten most used queries measured on it with their plans, indexes put where they are missing, numbers in the Result.
- Look at every place that lists, counts or searches people and say what it does with a hundred thousand.
- What stages 3 and 4 did in two ways is made one.

## Done when

`scripts/check` passes, and `decide_access` on the large database takes no longer than twice what it takes on an empty one.

## 40a. The large database, ahead of the rest (2026-12-27)

Alone, since it needs nothing of stage 4. **Owns:** `scripts/large` (or a better name), `docs/numbers.md` or its place in what is there, one migration for indexes (0040), and in `store` only the queries that it shows to be slow.

- A script that makes 100,000 people, 5,000 organizations and 1,000,000 sessions, with a log to match, in a few minutes and always the same. Uneven, as life is: one organization with 40,000 people, one person in 300 organizations, one app open to 2,000 organizations, a log of which one organization has a third.
- The ten most used queries (a sign-in in each way, `decide_access`, the front check, a refresh, the first page, the lists of people, apps and log, a search by name, the sweeps), each with its plan and its time on the large and on an empty database, with cold and with old statistics. `decide_access` no more than twice the empty one.
- Every place that lists, counts or searches people: what it does with 100,000. A whole list read into memory is a finding.
- Where a number is bad, mend it when it is an index or a query of a few lines. A larger change is a finding for the lead.
- In a container of its own with a limit on memory; never the shared test database.
- One night a week in CI it is made again and the ten times are compared, if that can be done without red from machines of different speed: compare rows read and plans, not milliseconds.

## 40b and 40c: what 40a found (2026-12-27, table in PR 119)

**Result, 40b (2026-12-27):** the wall on apps asks the function `person_apps()`, which looks up each organization of the person by the index, as `person_groups()` has done since 0027. Giving a code reads 3,966 rows and not 174,757, refreshing 155 and not 121,746. The wall by which a person becomes known to the owner of an app (`person_creates` on `subjects`) had the same fault and is asked in the same step, so it is in 0043 too, as `person_app_owners()`. `walls::the_walls_on_apps_let_through_what_plain_words_do` keeps the words of 0001 and holds both walls against them. `walls::a_look_at_one_app_reads_no_openings_of_others` goes red when the openings of others are read again. The walls for an organization (`served` on `apps` and `roles`) find theirs by the index and stay as they are.

Measured with 40,000 people in one organization, 5,000 organizations and 17,000 openings of apps to others. Deciding who gets in stays under twice the time of a small database; signing in, too.

**40b, the wall on apps** (hk-b17, branch `40b-wall`, migration 0043, two reviewers who do not see each other). The `person` policy on `apps` reads every row of `app_organizations` at each look at an app; giving a code does so about ten times (120 ms and 175,000 rows). It is most of what code, refresh, front check, home and own sessions take. No index helps: the policy has to be written differently and let through exactly the same rows. Shown by comparing both on databases made by chance, for reading and writing, for every person.

**40c, the rest.** In this order, since the first ones fail and do not only take long.

To measure the same: `scripts/large make` (about four minutes, 5 GB on disk, a container of its own with 4 GB of memory), then `scripts/large measure counted`, or `never`, `old` and `small`, each with a part of a call's name behind it for only those. A line has the call, the first and the middle time in ms, the rows read, the statements, the answer, and the two statements that read most. All numbers: [numbers.md](../numbers.md). A mend lowers its line in `scripts/large.rows`.

| What | How it is with 40,000 people | Why, as far as it is known |
|---|---|---|
| ~~Whom a second step for all touches~~ | **Mended** (PR 121): 0.4 to 0.9 s, in one statement. It was stopped at 5 s, and nobody could turn it on | `what_members_have` went through the members in a loop, each in their own scope |
| ~~The log's first page when Postgres has no statistics yet~~ | **Mended**: 3 ms and 57 rows. It was stopped at 1 s | it expects 62 entries of the organization, so it collects all 670,000 and sorts them, and does not go along `audit_log_pages` |
| ~~The whole organization for a file, without statistics~~ | **Mended**: 0.4 to 0.6 s. It was stopped at 1 s | it expects one person, so it puts the roles of all together again for each of them (`PEOPLE` in `plans/setup.rs`, the join with `GROUP BY`) |
| ~~The sweep of the log~~ | **Mended**: 0.2 to 1.3 s with nothing to do. It took 12 to 60 s, and once it gave up with old statistics | 13 statements in a transaction of its own for each of 5,000 organizations, whether it has something to remove or not |
| ~~Who cannot open an app~~ | **Mended**: 0.25 s and 95,000 rows. It took about 1 s and read 5.6 million | when nobody is left out it goes through all people in batches, and in each batch reads what was given to the groups of each person, and that is the same group for all |
| ~~How sign-ins to 50 apps went~~ | **Mended**: 0.03 to 0.07 s and 51,000 rows. It took 0.7 to 1.2 s and read 325,000, and with old counts it was refused | all open sign-ins of each app are read along `app_sessions_open_of_app` to find a few, twice |
| ~~Lists of people~~ | **Mended**, as far as it takes no index: 30 to 80 ms for each page where it took 65 to 110, 6 for an address, and up to 160 for a group of everybody until Postgres has counted | each page counts everybody (`count(*)`), and a search by name looks at every name |
| ~~The whole organization in the program's memory~~ | **Halved, and what is left stays** (2026-12-28, below): 90 MB for exports where it was 172 | `Setup` is one value with everybody in it, for a file and for each plan. Half of it was what the C library keeps for each thread |
| ~~Somebody in 300 organizations~~ | **Left as it is** (decided 2026-12-28, below): 15 to 20 ms for each decision, against 3 | The statement of `decide_access` collects the roles inside Hallkeep, the groups and the access for all 300 (14,000 rows) |

The first page of keys (0.9 s) was the same fault as each request with a key, and is mended in 40a.

Not measured: a cold disk, making a plan from a file.

**Result, first row (2026-12-27):** whom a rule touches is one statement for all members. It goes into the scope of each person itself, so no wall was opened and no migration was needed. With 40,000 people, of whom 38,352 are members now, it takes 0.4 s in place of being refused after 5 s, and 4 statements in place of over 50,000; about ten rows are read for each. `touches::one_statement_says_of_all_what_is_true_of_each` compares it on people made by chance with what a superuser reads, whom no wall stops, and CI does so on the next Postgres too. The old way stays in the database as the function `what_members_have`, which nothing calls any more; the next migration may drop it. `touches::more_people_take_no_more_statements` goes red when the statements grow with the people, or what is read for each does.

**Result, second and third row (2026-12-27):** both hold now whatever Postgres has counted, without a migration. The log is asked with sorting turned off, since an index has the order for whatever is asked; "of a kind" and "200 days ago" had the same fault and read 66,728 and 203,734 rows, now about 50. For a file, the people and who has which role are two plain reads that the program puts together. A look-up for each person was tried first and left: on a small database Postgres reads all roles for each, and a connection keeps that way while the organization grows. With counts from when it was empty, an organization of 1,000 people was already refused. `audit::a_page_is_read_alone_whatever_postgres_counted` and `plans::a_file_reads_each_person_once` hold it. All calls of the log and of the file were measured again in all four states, and a plan made from a file was not.

**Result, fourth row (2026-12-28):** the sweep asks first which organizations have anything old, a hundred in one statement that goes into the scope of each, and only those are gone through as before. No wall was opened and no migration was needed. What it still reads is `last_opened`, whole, once: it has no index by age, and 434,000 rows take a fraction of a second. When Postgres had counted the log while it was empty, the removal itself went through the whole log for each entry and never ended; now it goes through it once at most for each 5,000 that it removes. `audit::only_who_has_something_old_is_gone_through` holds both. What is left is in the function `purge_audit_log`, which asks for an organization's and nobody's with one `OR`: the next migration may ask for them apart, and then it always follows the index.

**With it, the log about a busy app by somebody who is seldom in it:** it read all that names the app. With 670,000 such entries it was refused after 1 s; now it takes 10 ms and 24 rows. Whatever is asked together, of app, person, kind and reference, is found by going around from one to the next, as two things that an entry names were already, so what is rarest says how much is read. A single thing asked was also at risk: until Postgres has counted, going through the whole log is as good to it as the index for that thing, so the statement now asks for an order that only that index has. A page looks up each entry by its id, which reads two rows for each and not one. `audit::what_is_asked_together_is_what_fits_all_of_it` compares every combination with a plain statement, and `audit::the_seldom_is_found_among_the_busy` counts the rows.

**Result, fifth row (2026-12-28):** who can and cannot open an app begins with what the app was given to, and looks for the people of each batch there; the other groups of each are not read. For one person it goes on as before, from the person. No migration was needed. The people themselves are read along the index of their organization, also with old counts, when a connection that kept its plan went through the people of others. Turning sorting off was not enough for that: Postgres sorts what an index has in half of the order by a switch of its own, and `follow_indexes` now turns both off, for the log and the waiting letters too. An app given to all 400 groups takes 9 ms for a thousand people, as it did at best before. All 40,000 people are still gone through when nobody is left out, a thousand at a time. `organization::who_cannot_open_an_app_is_told_without_the_other_groups_of_each` counts the rows, and `organization::who_can_open_an_app_never_differs_from_the_decision` now also compares what is told of who gave it, asked from the app and asked from the person.

**With it, two busy things in the log that never meet** (what a busy agent did, of a kind that only others do; found by the review of the fourth row): with 300,000 entries of each it was refused after 1 s, since going from one to the next costs a step for each entry. After 10,000 steps the rest is now read in order, each entry once: 0.1 s where the entry itself carries both, 0.25 s where one of them is an app that it names, and up to 0.5 s until Postgres has tidied the table. With 30,000 of each it takes 50 to 110 ms on a busy machine. What still is refused is a question that has to pass by some millions. The advice after a refusal names a shorter time first, since a smaller limit does not help there. `audit::what_is_often_and_never_meets_is_read_once` counts the rows, and `audit::what_is_asked_together_is_what_fits_all_of_it` compares every combination in both ways and where one goes on for the other.

**Result, sixth row (2026-12-28):** the sign-ins from before an app was last set are not read any more. The statement had asked for them with a time that it worked out beside a column, and behind the wall no index is used for that, so all open sign-ins of each app were read to keep a few. How far back the log of an app is looked at follows the index too when nothing was counted. No migration was needed. What is left: of an app that was set long ago and that nobody of its own organization opens, up to 10,000 sign-ins of others are gone through, about 2 to 4 ms for each thousand, so a page with very many such apps could still be refused; an index that begins with the app and the organization would end it. `explain::of_an_app_that_was_set_anew_no_older_sign_in_is_read` counts the rows.

**Result, seventh row (2026-12-28):** counting everybody was not most of it, it takes 14 ms of 40,000 people, and an index of its own for it, tried once, was no quicker. Most went to the groups of the 50 people on a page: for each of them all groups of the organization were read, or the whole index of who is in which was hopped through. They are looked up by the person now, and each group by its id. An address was looked for among everybody once a connection had kept its plan, which has to do for all that can be asked, so these two statements are planned anew each time: 316 rows in place of 80,000. No migration was needed. A search by a part of a name still looks at every name, 40 to 80 ms with 40,000 people; an index for that needs the extension `pg_trgm`, which comes with Postgres and has to be made in the database first. One try of it, for the count alone, took 10 ms in place of 17. `people::a_page_of_people_reads_the_groups_of_those_on_it` counts the rows.

**Decided, somebody in 300 organizations (2026-12-28): it stays as it is.** Each step reads less than the one before, and finds the same access for all 300 memberships. Running time of the one statement, by hand, counted:

| What it reads | An app given in one of them | An app given in 299 |
|---|---|---|
| As it is | 15 ms | 20 ms |
| Without the roles inside Hallkeep | 9 ms | 14 ms |
| And groups only in the app's own organization | 8 ms | 12.6 ms |
| And access only where the app was given to anybody | 6.5 ms | 13 ms |

Most of what can be had, 6 ms, is in leaving out the roles inside. Then "no roles" could also mean "not asked", in the decision about who gets in, and somebody would one day take the one for the other. That is not worth 6 to 9 ms for one person who belongs to very many organizations.

**Result, last row (2026-12-28):** the image sets three things for the C library, so ten exports of 40,000 people at once take 90 MB and not 172, and 500 one after another no more than that. The first try was `MALLOC_ARENA_MAX=1` alone, measured with passkeys only. The reader of PR 168 tried passwords, and there it was worse than nothing: a program with 256 MB was ended within seconds. With the other two, passwords beside exports, lists and plans hold a third to a half of what they did. Signing in is as quick, except while somebody exports so many without a pause: then 5 to 16 % fewer with a password ([numbers.md](../numbers.md#memory)). `console-apps-grafana.spec.ts` asks the C library in the running image whether it goes by them. That the rows and what is made of them are held at the same time stays as it is, for 52.

**An export could not be planned again** when it was longer than the 1 MiB that a plan takes, and the export, the command and the API said that it could. This organization's has 7.3 MB. They say so now, and how to split it. `plans::size::an_export_that_is_too_long_says_how_to_plan_it` does what it says and finds that nothing changes. The limit was not raised.

**Result, `held-bodies` (2026-12-28, R55):** a limit for unfinished requests, in `crates/hallkeep/src/bodies.rs`, for every route. The first 8 KB of each are free: a new passkey sends some 800 bytes here, a form of the sign-in pages under 100 and a signed request of a SAML app a few thousand. What it costs and how it was tried is written here once it is on `main`.

**Result, `room-by-memory` (2026-12-28, R55):** how many connections can be open goes by the memory that the container, the service or the machine gives (`crates/hallkeep/src/memory.rs`), up to 4,000 as before, or by `HALLKEEP_OPEN_CONNECTIONS`. A head has 32 KB in place of 64, and what works on a request begins when its first bytes are there, so each connection keeps less. When no network has many of them, whoever has kept Hallkeep waiting longest makes room, and work counts only after 5 seconds. What the system keeps for a connection has an end in both directions and is counted, which makes the number half of what it was with little memory: 560 with 256 MB, 1,700 with 512, 4,000 from 1 GB on (`crates/hallkeep/src/sockets.rs`). What somebody did not take is thrown away when their connection ends, and an answer that nobody takes counts as waiting. That costs whoever is far away without a proxy near Hallkeep: a long file from them comes at about 260 KB a second at 100 ms there and back. Whoever is ended while they still send can see a broken connection, as before: to throw away what still comes for some seconds holds connections open just when there are too many. What a sign-in page sends is read up to 16 KB in place of 64, what a passkey says of itself up to 1 KB, what the browser says beside it up to 4 KB, and a new passkey up to 8 KB, four at once: nobody is asked for the statement of its maker, and should one come all the same, that of Windows Hello has two certificates and makes it 4,416 bytes.

**Result, `made-files` (2026-12-28, R54):** what is in a file or in JSON is counted before it is read, and refused with what to do, the same by API, command and MCP. A file may have 70,000 tables and 400,000 words, signs and line ends: twice and a third more than the fullest that says something real, 1 MiB of the smallest groups there are (35,000 and 281,000) or of people with a role each in an app (303,000 pieces). In JSON the values may take twenty times the most that is read of it at that place, which the secrets of a full file stay under, the most that anybody sends. How many files are read at once was limited already, for the program and for each organization (R20). Looked at too, and left: a form with very many names, a passkey's own data, a signed request and an outside login's metadata. Not in this: an answer that Hallkeep itself makes, whose lists have their own ends.
