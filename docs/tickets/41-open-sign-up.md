# 41. Open sign-up, and keeping fakes out

**Outcome:** someone new to an app makes themselves in under a minute, and a script that makes ten thousand gets tired first.

**Read:** ADRs 0002, 0007, 0008; results of 12 and 13.

**Owns:** its modules in `signin`, `store`, `api`, `console`; refusals R12, R13, R25 as far as sign-up goes.

## Build

- **Off until an app switches it on.** Who signs up becomes a member of an organization the app names for it, or makes one (42). What is asked: address and a way to sign in; more only if the app says so.
- **An address counts once it is proven** by a code. Until then nothing is reserved, and nothing is kept for longer than a day.
- **An address that is known already** gets the same page and the same time; the mail it receives says that they are here already and how to sign in.
- **Against fakes:** limits by network and by address's domain, throwaway domains by a list that ships with the program, off until the operator turns it on, and can be added to, and a place to plug in a captcha of the operator's choice, off by default. Every refusal tells a real person what to do.
- An organization can ask that new people wait for a yes, or allow only certain domains.
- Mail cannot be used to flood a stranger: limits by receiver.
- Terms and privacy addresses of the app are shown, and what was agreed to and when is kept.
- **An address with an open invitation there:** whoever signs up to a customer with it is led to that invitation and does not join beside it. Otherwise a customer can end up without an owner: the invited first owner signs up before opening the letter and is a plain member, the invitation then says that they belong there already, and an app's key invites no owner. Test: the first owner signs up first, and is the owner in the end.
- **Letters of all customers together:** the limit counts for each organization, so whoever makes ten customers has ten times the letters. A limit for each person who makes them, or for each app, has to stand above it.
- **An app's own server makes customers by itself** only after a person has said so once for that app: a switch on the app, off until then, that a person turns on, or an agent whose request a person says yes to. Whichever of 41 and 42 builds the route builds the switch. Until then no key makes a customer without a yes.

## Done when

Browser tests at 360 px. A script with 200 addresses behind it is slowed as the ticket says while a person on the same network still gets in. 500 timed tries do not tell a known address from a new one.

## On paper (2026-12-28), agreed

By reading alone: nothing here is built, tried or measured. "Known" is somebody who signs in to this Hallkeep already, for whatever organization. "There" is the customer that the app takes people into.

**Three things carry it**

1. **Digits first, and everybody the same until then.** One page asks for an address, the next for six digits. What anybody learns, they learn after the digits, and only of the address that they came from.
2. **At first everybody goes into one organization that is made for them** ("Customers of Notes"), as plain members. Whoever makes a customer of their own is its owner, and an owner invites 200 people a day under a title that they chose. That comes later, with a limit above all of an app's customers.
3. **An open invitation is taken by the sign-up itself,** inside the store, and not by a page that somebody could go around. So there is no moment in which the first owner can become a plain member. One that is suspended or over counts as none.

### 1. The walk

It begins at an app, never at an address that somebody has to know: "New here? Sign up" on the page of the sign-in, only while the app takes people. An app's own button leads straight to it with `prompt=create` (OpenID's "Initiating User Registration", which says nothing of somebody who is signed in; what we do then is under the table). An app by SAML or behind a front check has the link alone. One column, the pages of the sign-in, no script.

They take the app's look as those do (43): on the side where somebody types, nothing of it but the colour. 43b's line says on each whose sign-in it is. The pages that turn somebody away take none.

**Page 1, "Sign up to Notes".** *Your email address.* Button **Send me a code**. Below: "I have been here before: sign in". Small: "You get six digits, and type them on the next page. Nobody is signed up before that." A signed-in browser sees another page (below).

**Page 2, "Look at your email".** "A letter is on its way to **robin@example.com**. It can take a minute." *The six digits.* Button **Go on**. Below: "No letter? Look in the spam folder, or ask for another. If the letter says that you are here already, sign in."

| | New | Known | Invited there | Ended there |
|---|---|---|---|---|
| **Page 1 and 2** | the same | the same | the same | the same |
| **Letter** | "Type these digits to sign up to Notes. If you did not ask for them, do nothing" | "You are here already. These digits sign you in." When no organization of theirs takes a code: no digits, "sign in with your passkey", and how to get back in without it | as new, or as known | as new, or as known |
| **After the digits** | "What are you called?", one name, the first and last name if they like. "Northwind Dental sees who here uses Notes." Button **Sign up to Notes** | They are signed in, by the way that a code by mail goes today: a second step is asked for if they have one. Then the page of somebody signed in | "You are invited to Customers of Notes, as its owner." The name is filled in as whoever invited them wrote it. "Northwind Dental sees who here uses Notes." Button **Join** | "You cannot sign up with this address. Somebody belonged there with it before, or still does. If that is you, sign in, or ask an admin there to invite you. If not, they can invite you too, or use another address" |
| **Then** | Notes opens | | Notes opens. They have the role and the groups of the invitation, and the app: with the role in it that the invitation carries (42c), or else as anybody who signs up. Never both | Nothing was changed |

**Signed in already:** "Sign up to Notes as **Robin Vega**?" with the address that Customers of Notes will show (a choice when several count as theirs; a code first when none does), and "What of this is yours?" as at an invitation, when there is something to ask, and the line on what Northwind Dental sees. Below, "I am not Robin Vega". Somebody with access reads "You have Notes already" and a button that opens it. Somebody who belongs there and lost access is led to asking for it. Somebody ended there reads the page above. The page that says "You do not have access to Notes" gets the same button, which is how somebody known arrives who signed in first.

**`prompt=create` with `organization`** (42b). The id has to be that of the organization that the app takes people into. Any other gets one page, whether there is such an organization or not: "Notes takes nobody in there by signing up. Ask for an invitation, or sign in". Said on page 1, so that nobody signs up first and is refused by the app's own request afterwards; and nobody is put into another organization than the app asked for. Without `organization` the app opens through the one that they have just joined, and the claim says which. `create` beside another value of `prompt` is refused as `invalid_request`: the standard advises against the two together.

**That a stranger cannot tell the first four apart:**

- All that is asked before the digits is asked of the app and of counts, never of the address: is sign-up on, does the domain fit, is there room. Each of these refuses alike whoever has the address.
- A letter really goes out in all four cases, so not even the mail server's time differs, as it does today between a letter and none. They are taken by the clock, with the codes.
- The one page for whoever was ended fits the three to whom it can happen: the person, a colleague who has the address now, and somebody who was invited again by a link passed on by hand and is in without having shown the address (both rows of `later.md`).
- Whoever reads the mailbox learns that somebody belonged there. An invitation tells them the same today.

### 2. What is kept, and what a stranger costs

| What | Where | How long |
|---|---|---|
| Address, sealed digits, the browser's hash, the app | a row of `email_codes` with a purpose of its own. Beside an address and the digits that were sent there it needs only the app | 10 minutes; an hour once the digits were right, so that a name can be typed. Taken at the end by the change that makes the person, in one statement: of two tries one gets it |
| Where they were going | the pending request, as at every sign-in | an hour |
| Counts of tries | hashes, no address | a day at most |
| The letter's job | the id of the code and the network, no address, as for every code today | 30 days |
| The name | nowhere before the last button | |
| Whoever signed up | person, address, membership, access, session, two entries in the customer's log: about ten rows | until somebody ends it |

**Walls.** `sign_ups` (app, its organization, the organization that people go into, since when it is on) is written and read by the app's organization, and read by `find_app` with an app's id, never as a list. The half-done sign-up belongs to a browser, in the scope `sign_in`. The app's maker sees neither who began nor who gave up. That somebody signed up stands in the customer's log alone. **The store takes the row with the digits itself:** today `sign_up` believes whoever calls it that an address was shown, and after this it does not have to.

**Limits.** Counted before the address is looked at, over all copies.

| Counted | At once, then | Counts also when the digits were right | Whom it hits by mistake, and what they read |
|---|---|---|---|
| Letters to one address, all networks (what follows a `+` left out) | 6, one each 4 hours | no | Somebody whom a stranger has spent it for. "Letters enough went to this address today", when the next can go, and that somebody known signs in as always: codes for signing in are counted apart |
| The same address from one network | 5, then a minute that doubles, 15 at most | no | Somebody whose mail is slow |
| Letters from one network | 300, one each 10 s | **yes** | A hall of more than 300 people. "Many are signing up from where you are. Try in a minute, or from another network, such as your phone's" |
| One domain from one network | 50, one each 5 minutes | **yes** | A class of 60 with addresses of the school. The same words |
| One domain, all networks | 500, one a minute | **yes** | A large company on the first day. Not counted for the large mail services, which are a short list in `crates/sign-up`; today it stands only in a test there |
| Letters of one app whose digits nobody typed | 1,000, one each 90 s | no | **Everybody new at that app, below** |
| Tries at one code | 5 | | Asks for another |

The two on domains come with part 3, the others with part 1. **What part 3 made of them is under its result.** A right code must not give back what stands under "yes", or a script that reads its own mail would never be held up.

- **A script with 200 addresses of its own domain** at one network gets 50 letters, and the other 150 take over 12 hours. The network has 100 left, so a person there still gets in. One that never stops uses up the network as well, and then whoever is new there waits, as with codes today.
- **Ten thousand sign-ups** from many networks: a week with one domain, some eight hours with ten. This slows a script and does not stop one with money. What stops it is a yes for each, or only certain domains.
- **The weak place is the app's own limit.** Four networks can use up its 1,000 letters, and then nobody new signs up to that app until there is room. Without it the same script writes to a million strangers through the operator's mail server, and then everybody's codes land in spam. I take the first. Whoever is known signs in meanwhile, the maker sees it on the app's page, and the operator sets the number.

### 3. What a stranger asks of the store

None goes through the people of the organization. `strangers.rs` names each, and holds it.

| Question | When | How it stays quick with 100,000 people |
|---|---|---|
| Does this app take people, and where | page of a sign-in, page 1 | the key of `sign_ups`, asked together with all others of that moment |
| Is there room | page 1 | rows of `tries` by their key; what is refused is remembered for ten seconds |
| Keep the row and the letter | page 1 | two rows written |
| Whose is the address, does a code let them in | when the letter is written, by the clock | one address by its unique index |
| Are the digits right | page 2, after a count | the row's key |
| Invited there, ended there | after the digits | `invitations_of_address`, `memberships_of_address`, one person's place by its unique index: all three exist |
| Make the person | last button | the same once more under the lock, then about ten rows |

**The lock, measured** (PR 187; 96,000 people in the organization, a Mac at a load of 40 to 55). A sign-up reads the same few rows however many people there are, whatever Postgres has counted, and takes 14 to 50 ms, most of it 42 statements one after the other. It holds the whole organization, as each change there does. 50 at once are all in after 1.0 to 2.6 s, over two copies of the program after 1.0 to 3.2 s, and none is turned away. So the lock stays as it is. What was wrong is the line before it: an admin's change waited behind all 50, and with 150 it was turned away once. Whoever signs up now has a line of their own, of which one at a time stands among the changes: an admin waits 0.03 to 0.7 s, and an end as long as alone. Of 150 at once 49 are told to try again, and what they typed has to stay good for that.

**Not mine, but it follows:** such an organization cannot be written into one file (over 36,000 people it is refused, `later.md`), and its lists count everybody at each page (40 ms with 40,000).

### 4. What an app's maker sets

**Simple:** one switch on the app's page. "Nobody can sign up by themselves" and **Let people sign up**. Before it is pressed: "Anybody with an email address can then open Notes. They go into *Customers of Notes*, which is made for them, and not into Northwind Dental. Its owner is ops@example.com, who gets an invitation." The owner is filled in with whoever presses. Without a mail server it cannot be turned on, and the page says so. Turning it off stops new people and touches nobody who is in; turned on again it goes on with the same organization.

**Advanced** (closed, with how many are not as usual):

| Setting | Usually |
|---|---|
| Each makes a customer of their own, as its owner. It moves up to the simple ones when it is there (part 4) | off |
| Only addresses of these domains | all |
| New people wait for a yes: they belong there, the app is not open, and an admin is asked with what 25b built | off |
| Terms and privacy addresses | **43c's**, of the look: `terms_address` and `privacy_address`. Nothing of them is set or kept here |

**The operator's,** for all apps: throwaway domains (41a, off), letters a day for each app, the large mail services.

| | |
|---|---|
| API | `GET`, `PUT` and `DELETE /apps/{app}/sign-up`, for whoever may manage apps |
| Command | `hallkeep app sign-up notes --owner ops@example.com`, `--off`, and without either what is set |
| File | under the app, once every setting is there. Turning it on makes an organization, so a file only turns it on where that is made already |
| Agent | the same through the API and its tool |

**What waits for a person when an agent does it:** turning it on, and whatever lets in more people than before (a domain more, no yes any more, each a customer of their own). It waits **also in an organization that lets its agents do without a yes,** as 42's switch does: turning it on makes a customer, and strangers come in from then on. Turning it off, and whatever lets in fewer, goes at once. The switch by which an app's own server makes customers is 42's (`apps.makes_customers`), and neither turns the other on. Whichever of the two is built first builds the "whatever the organization says".

**What somebody agreed to** (part 7). The two links stand on the question side, where 43 puts them; at 360 px that is above the button. Beside the button are our own words and no link, so that nothing of a look is there: "By signing up you agree to the terms of Northwind Dental, linked on this page." Without a terms address nothing is said and nothing kept. Kept are the person, the app, both addresses as they stood on the page, and when. If they changed while the page was open, it is shown again. What stood at the address that day Hallkeep does not know.

**The place for a proven domain** (42g). Whether somebody comes in at once or waits for a yes is decided in one place in the store, from the setting and the address that was shown. There 42g adds one more reason to come in at once. It goes around the yes and around nothing else: not around "ended there", not around the limits, and not around the domains that are let in.

### 5. The cut

Sizes are guesses from what invitations and codes took, tests included.

| | What | Lines | Needs |
|---|---|---|---|
| **1** | **Somebody new signs up to a real app.** 0052 and R57: `sign_ups`, the purpose of the code, the switch by the API with its yes, which makes the organization; the link on the sign-in, both pages, the letters, the name; an invitation is taken, with the app that it carries if 42c is there first, and otherwise 42c adds that; whoever was ended is told; limits by address, network and app; the lock measured; 200 timed tries. Somebody known is signed in, and reads that signing up with what they have is not there yet. **No passkey is made on the way:** the code that they typed signs them in, and their own page offers one | 1,450 | 40-2 |
| **2** | Known and signed in, the button on "You do not have access", `prompt=create`, a passkey at the last step, the command | 1,100 | 1; with `organization` once 42b is there |
| **3** | Fakes: domains, the list of 41a with its three mends from `later.md`, the operator's settings, what nobody answered from one network, the script with 200 addresses, 500 timed tries | 950 | 1 |
| **4** | Each a customer of their own: its title, ten for each person (those that an app's key made for them do not count, which has 5 a day for one owner's address in 42e), **one limit for the letters of all customers of an app**, and an invitation to another customer of that app is offered first (a new wall: by a shown address, over the customers of one app) | 1,200 | 2, 42a, 42c, 42f |
| **5** | The console's form, and the file | 1,000 | 2 |
| **6** | Only these domains, wait for a yes | 700 | 3 |
| **7** | What was agreed to and when | 350 | 43c |

If 1 grows past 1,500, the page for whoever is invited goes first, and not the taking of the invitation. Before a real maker uses it: 1 to 3. Two readers for 1 and 4, since they let people in.

**R57, as I would write it:** Somebody who signs up where the app takes nobody, or into another organization than the one it names, whatever the request says; without digits that came back in the same browser, or twice with the same; beside an open invitation; with a role that no invitation gave them; back into a place that they were ended in; and a stranger who learns before the digits whether an address is known, invited or ended. Turned on by an agent without a yes, whatever its organization lets agents do.

**Tests that decide:** the first owner signs up first and is the owner in the end; four addresses, one of each kind, whose pages, status, headers and letters' times do not differ; 50 with the same digits make one person; the digits in another browser; sign-up turned off, the app turned off or closed there, and the invitation ended, each between the digits and the button; `for_a_person` over the API (`later.md`).

### 6. Left out of the first version

- **A captcha, and the place for it.** Our pages allow no script from elsewhere (ADR 0008), so it cannot stand on them. When somebody needs it: the browser goes to a page of the operator's and comes back with a signed word. Nothing in the parts above stands in the way.
- **A yes of the app's maker to each new customer.** Whoever is asked in part 6 is the organization that people go into.
- **Signing up without an app,** a public list of apps that take people, and links that bring somebody in without a letter.
- **A password at sign-up,** and more fields than a name.
- **Removing whoever signed up and never came back.** Nobody can tell them from somebody on holiday.
- **An app's title in the letter that looks like an address or a number:** it is left out there, as in invitations, and not refused.

**Not known:** how many real people have an address at a throwaway domain; whether 1,000 letters are too few for a launch; how letters to strangers do at Google and Microsoft.

**Decided by the lead (2026-12-28):** everybody goes into one organization at first; the app's limit stays, and part 3 makes it harder to use up, with a count of the letters that nobody answered from one network at one app, about 100, so that it takes ten networks and not four; turning sign-up on, and whatever lets in more, always waits for a person. Migrations: part 1 0052, part 4 0059, part 6 0060, part 7 0061. Part 1 comes before 42c. The captcha and its place are on the owner's list.

## Result of part 1

Somebody new signs up to an app that takes people: "New to Notes? Sign up" on the page of the sign-in, an address, six digits, a name, and Notes opens. Whoever is invited there joins as what the invitation says, by the same button. About 1,450 lines without tests, and 1,900 of tests.

**Decided while building**

- **The store takes the digits,** in the change that makes the person. A row of `email_codes` with the purpose `sign_up` names the app, and once the digits were right it is good for an hour (`shown_until`), in that browser. What nobody got in by leaves it as it was, so whoever finds the line full tries the same button again.
- **It is `POST /apps/{app}/sign-up`, not `PUT`:** the API has none. Asked again it changes nothing. `owner` is asked for only the first time.
- **The row outlives turning it off,** and turned on again it goes on with the same organization. When that closes the app the row goes, and the next time makes another.
- **A yes holds although the customer that waits has another id by then.** An agent that asks again would otherwise ask for something else each time. What the yes is compared by leaves out the id and the short name of the customer to be made.
- **Whoever is known is signed in by the digits.** Until part 2 they cannot sign up with what they have: where the app does not open for them, its page says that it takes people who are new, and that for them an admin opens it.
- **The last button is counted for each network before the line of 100** in which everybody waits who signs up there: 50 at once, two more each second, and nothing gives them back. Before that, whoever had good digits could have kept the line full. It is done in the pages' time (3 s), so whoever waits in vain hears it soon, and their digits are still good.
- **A letter counts for the network, the address and the app as one,** or for none of them. While an app had no letters left, each try cost the address one of its own, and after six it read that letters enough had gone to it.
- **A wait of two seconds or less is told as that alone,** on every page of the sign-in: "Try again in a moment". It is also what somebody gets when there was no turn to count their try. Of 80 people who pressed once at the same moment, each from a network of their own while the counting was held up, 36 had read that they tried too often and 40 that many sign up from where they are.
- **The yes begins with the strangers,** and says that whoever was ended in the app's own organization can come as somebody new. That stays so, since any second address does the same.
- **The page for whoever is invited is the page of the name,** with one sentence more and another button.
- **A file does not say whether people can sign up** (part 5), and an export does not mention it.

**Two walls:** that the organization is the one the app names is asked in the statement and held by row security as well, so taking it out of the statement turned no test red. The same for the purpose of the digits, which the table's own checks hold. **One wall:** that the organization was made for the app is asked by the statements alone. The key to `app_organizations` asks only whether the app is open there. Nothing writes a row that names another one, and `sign_ups::nobody_signs_up_into_an_organization_that_was_not_made_for_the_app` writes it by hand.

**Measured by a reader** (debug build, a busy Mac): with up to 10 networks that press the last button without a pause, at the most 1 honest person in 100 is turned away, with 40 networks some 10 to 20 in 100, and they get in on the third try with the same digits. A hall of 300 behind one address is in after 2 to 3 minutes.

**Not checked:** how the pages are with 100,000 people behind them (the questions are held to what they read, `strangers.rs`, and the lock was measured in PR 187); a mail server that is slow; the app's limit used up by many networks against a real mail server.

## Result of part 2

Somebody who is signed in signs up as who they are, with one button and no letter. The page "You do not have access to Notes" leads there, and so does an app's own button with `prompt=create`. Somebody new can make a passkey at the last step. `hallkeep app sign-up notes` shows whether people can sign up, `--owner` lets them and `--off` stops it. About 1,150 lines without tests, and 770 of tests.

**Decided while building**

- **It asks for a sign-in from the last 15 minutes,** as an invitation does, since it can end what else gets in as them. Until then the page says their name and no address.
- **What of this is yours, and what stops working, are the parts of the invitation's page,** which both now draw from the same place (`Theirs`, `Joins`).
- **Whoever has several addresses chooses first,** on a page of its own. An address that has not been shown to be theirs is not among them. Whoever has none is led to the page about how they sign in, and comes back.
- **An app that is theirs and asks for another way to sign in counts as "You have Notes already":** its button leads to what is missing.
- **An invitation is told only of an address that counts as theirs.** `asked_at_sign_up` says so, in the same look that says whether somebody was ended there.
- **`prompt=create` leads to the sign-up once.** Whoever comes back from it with the same request goes on as after a sign-in. It is refused beside any other value. For an app that takes nobody it leads to the page that says so.
- **The plain button comes first and the passkey after it,** so the Enter key makes none, and the page works without a script.
- **The page without access says at once what is so.** Whoever may sign up gets that button. Whoever belongs to the customers and had their access taken reads that, with asking as the button, and whoever was ended there reads that an admin there can invite them. All of signing up leads such people back to this page. It says the same to every session that has no sign-in of its own: sign in in a way of your own, or ask an admin.
- **The last line of every page of signing up names the app and whose it is,** as on the other pages on the way to an app.
- **Whoever belongs to the organization that the app is from, or did, goes by its word alone** (`SignedUp::GoesByOwner`). The app has one id for them there and as a customer, so signing up as who they are gave them back what an admin had taken. It counts whatever became of their access: never had it, taken by name or with a group, a no to "Ask for access", ended. They read whose app it is and that they need the word of an admin, in the same words whether they belong there still or not. "Ask for access" stays, and says whose admins it asks: all that they belong to by now, since a yes of another organization where the app is open counts too. Where the app named an organization no name is said. An app's own button with `prompt=create` leads to the same page.
- **`--owner` turns it on again as well,** and then changes no owner. A key always waits for a person's yes, so the command most often prints the link for that.
- **Somebody else at the same browser** opens "I have never signed in here" and gets the page for an address, with nothing on it of who is signed in.

**Tried by breaking them:** 15 deciding lines, each red now in a test that is about it. Four had none at first, and have one since: the session and what is new at the first step of a passkey, a request that an app sends as a form, and an app that asks for another way to sign in.

The rule on whoever belongs where the app is from has five more: both looks before the page, the change itself, an ended membership, and the button on the page without access.

**`organization` beside `prompt=create`** is as written above. Any organization but the one that people come into gets one page before anything is typed, "Nobody gets in there by signing up", in the same words whether there is such a one or not and whoever is signed in. Whoever has the app through another organization can still sign up into the one that the app named.

## Result of part 3

A script is slowed by the network it comes from, by the domain that it bought and by its share of the app's letters, and an office of 100 people behind one address gets in on the same morning. No table and no migration. About 810 lines without tests, and 720 of tests.

**The limits as they are now,** in place of the table under 2:

| Counted | At once, then | Counts also when the digits were right |
|---|---|---|
| Letters to one mailbox, all networks | 6, one each 4 hours | no |
| The same from one network | 5, then a minute that doubles, 15 at most | no |
| Letters from one network | 300, one each 10 s | yes |
| One domain from one network | 120, one each 10 minutes | yes |
| One app from one network | 125, one each 14 minutes | no |
| One app from one site (a /48 of IPv6, or one address of IPv4) | 20 while more than half of the app's are used, one each 14 minutes | no |
| One app | 1,000, one each 90 s | no |
| All apps from one site | 20 while more than half of all are used, one each 5 minutes | no |
| All apps | 3,000, one each 30 s; an app that has no more than 100 open is not held back by it | no |
| The last button, one network | 50, two a second | yes |
| The last button, one domain from everywhere | 500, one a minute | only when they joined |
| The last button, one mailbox, somebody new | 5, one a day | only when they joined |

Those of the app and of all apps go by the operator's number, 1,000 if nothing is said.

**Decided while building**

- **120 for one domain from one network, not 50** (agreed by the lead). 50 were half of the office of 100 that has to get in, and some ask twice. After that it is one each 10 minutes and not each 5, so a script with one domain has 144 a day more and not 288.
- **A domain over all networks is counted at the last button** (agreed by the lead), and not at the letter. A letter can be asked for with anybody's address, so whoever asked for 500 of a company's would have kept its people out. Only somebody who read the letter counts now, and it is given back when they did not get in. Whoever is invited does not count.
- **What is one mailbox** goes by the large mail services: what follows a `+` is left out everywhere, dots at Gmail alone, and `googlemail.com` is Gmail. The address that is kept stays as it was typed.
- **A domain is the one that was bought:** `a.shop.example.com` counts as `example.com`. Below endings such as `co.uk` it is one label more. That is a short list and not the public one: an ending that it does not know counts everybody below it as one domain. The operator names it among the shared ones then.
- **Letters to people who sign up have a quarter of the places** while others wait, and all that others leave. The order was that they never go before a code of somebody known. With none at all, a flood of codes would have kept everybody new out for as long as it lasts, and a quarter costs those who sign in a third more time at most.
- **A throwaway address is refused before anything is counted or looked up,** and the page says that this kind is given up soon, not that no letter comes: a few on the list pass letters on. Whoever is signed in and invited is let in with it, since an admin chose that address. The page for an address says the same to all, invited or not: whoever is invited opens the link in that letter.
- **A line for a whole ending** (`com`, `co.uk`) is refused at the start, in the shipped list by a test, and a file may begin with a byte order mark.
- **A site counts only while few letters are left** (after two readers, 2026-12-29). One proposal was to count all networks of a /48 as one for every letter, the other to do so only while more than half is used. It is the second: phone networks give each phone a network of its own, so the phones of many people who have nothing to do with each other can be one site. Measured with 29 and with 90 networks of one site at five apps: it has 500 letters at each of three apps and none at the others, and an office elsewhere gets its 20. The first would have stopped it at 125.
- **An app with little open is spared** when all apps together have no letters left, so a flood of one organization's apps does not shut another's. Its letters are counted all the same, so the others wait longer for theirs. That costs the mail server a tenth of an app's number for each such app, and at most as much again as all have.
- **One mailbox makes five people, then one a day,** counted at the last button and given back when they did not get in. Whoever is invited or signed in does not count.
- **Whether one app or all are used up** is told on no page, since it says that others here are flooded: one text, one code (`sign_up_held`). The log has them apart. The seconds until the next can go out still differ.

**Whom it still hits by mistake:** a site that has used more than its 20 while an app is short waits until the app is not, so of phones that share one some read that many are signing up from where they are. More than 120 people with one company's addresses behind one address on one morning. They read when to try again, and that another network helps. An operator can name the domain among the shared ones. The last button takes two a second from one network after the first 50, so an office that presses faster reads "Try again in a moment" and keeps its digits. One line at somebody's home can keep an office of 100 waiting: they get in 20 at a time, the last after about 20 minutes, or an hour at an app that is flooded itself, if they come back when the page says. Whoever tries sooner may get in sooner. Nobody is shut out. Whoever asks for a letter just as others type their digits is counted apart from them, so nobody is held by what another one has to leave.

**Measured:** 125 each of an address that is new, known, invited and ended took 50, 52, 53 and 53 ms in the middle (debug build, a busy Mac).

**Not checked:** the shares against a real mail server; how many real people have an address at a domain on the list.

## Part 6 on paper (2026-12-29)

Two settings of the app's maker, both off: **only addresses of these domains**, and **new people wait for a yes**. Whoever signs up while the second is on belongs there as always, the app is not open to them, and an admin of the organization that they went into is asked, as 25b asks.

**Kept:** two columns of `sign_ups` in 0060, `domains` (none means all) and `waits`. Nothing new for who waits: the change that makes the person writes `asked_access` in place of the access, by name of that organization, with the job that passes it on. **Decided** in one place, `takes_in`, under the lock, from the row and the address that was shown. The pages before it only say what it would do. There 42g adds its reason to come in at once.

**API:** `domains` and `waits` in `POST /apps/{app}/sign-up`. What is left out stays as it is, also when it is turned off and on again. The command gets `--only northwind.example`, `--all-domains`, `--wait` and `--no-wait`.

| Who comes | Domains | Yes |
|---|---|---|
| Invited there, by an invitation that is open | not asked | not asked: an admin there chose them |
| Known, signed in, with an address of theirs | asked of the one they choose | asked |
| Was ended there, or goes by the word of the app's own organization | stays out, as today | a yes cannot be asked for by signing up |
| Belongs there already when a setting changes | stays | stays |

**What could shut somebody out**

1. **Nobody is there to say yes.** The first owner is only invited when sign-up is turned on. Who signs up before they join waits, and the letter to admins goes out for the first who waits, when there is no admin yet. So nobody would ever be written to. Whoever joins there or becomes one who may answer, while somebody waits, gets that letter then.
2. **Turning the waiting off lets nobody in who waits already,** and somebody new walks past them. They stay until an admin answers. The answer to the maker says so.
3. **Whoever pressed "Ask for access" before they signed up** has an asking there that went to nobody, and 25b notes no second one while the first waits. They would belong there with nobody asked, so signing up puts a new one in its place. With ten things waiting nothing is noted either: the last button says so before, and signs nobody up.
4. **A flood hides the honest.** Each fake is one more in the list, and a no is given one at a time. Part 3's limits hold it to some hundreds a day for each domain. Answering many at once is not in this part.
5. **A domain is meant exactly.** `northwind.example` does not take `mail.northwind.example`. A whole ending is refused, as with the operator's lists.
6. **30 days without an answer** end the asking, as in 25b. They can ask again on the page of the app.

**What could let somebody in who should not be**

1. **The last domain taken off the list means all.** So "fewer domains" is judged by whom it lets in: from some to none is more, and waits for a person's yes when an agent does it. So does each domain more, and the waiting turned off. Of two changes at once, one that lets in more is enough. Whatever lets in fewer goes at once.
2. **An address from years ago.** Somebody known signs up with an address that they showed once, and may have left that company since. With domains set, they show it again by digits on the way, unless they did so in the last ten minutes. There is no way to do that today: a code is offered only for an address that is not shown yet, and `verified_at` keeps the first time. The sending is there (`code_to_show`), and the used code's own row says when.
3. **An agent can say yes** to who waits, if an admin of that organization gave it a key that may give access: 25b has it so.

**What it could tell a stranger**

1. **Which companies are customers.** Refused by its domain before the digits, anybody could try one name after the other. So the page for an address says to all alike that only addresses of certain domains can sign up, and names none. Whether theirs is one stands on the page after the digits, where only somebody who reads the mail there comes. It costs a letter that was in vain.
2. **Who is invited or known.** Neither is said before the digits, so an address outside the domains gets its letter like any other: it may be invited.
3. **Who said no.** Not a name, only the organization, as in 25b.

**Refusals first:** a domain that is not on the list, by each way in, and a setting that changes between the digits and the button; nobody's app opens who waits, by any app page or token; four addresses (inside, outside, invited outside, known) whose pages and times before the digits do not differ; an agent that empties the list; the letter to an owner who joins last; B's admins on A's settings.

**Size:** some 550 lines without tests and 500 of tests, in one part. If it grows past 1,500, the domains go first and the yes after them.

**For the lead to say:** (a) the domains are told only after the digits; (b) fresh digits for somebody known, where domains are set; (c) an agent with the right to give access may say yes, as in 25b. I would take all three.

**Decided by the lead (2026-12-29):** yes to all three. For (c): where agents wait for a person, a yes to somebody who signed up from outside is one of the changes that wait, and the person's page says that it is somebody new from outside, with the address that they showed. Turning the waiting off says how many wait and that they go on waiting. The list of who waits can be narrowed by domain, and many turned away in one go if that stays under some 80 lines.

## Result of part 6

Both settings are there, by API, command and MCP, off until somebody sets them. They are kept in 0060 with one more column: `memberships.is_stranger`, for whoever signed up by themselves and was let in by nobody yet.

**What came out otherwise than on paper**

- A code counts as fresh for an hour, and not for ten minutes: that is how long digits last for whoever is new, and one time is easier to explain. Any code that was typed in the same browser counts, also one to sign in with.
- Whoever is known and whose address was not shown just now is asked for a code first, whatever its domain is, and reads only after it whether the domain is one of them.
- The letter to an admin about somebody from outside names neither the name nor the address: both were chosen by a stranger. The list has them.
- `waiting` counts a moment late, since a job passes the asking on.
- Whoever can answer and could not before is written to when somebody waits already, also where nobody signs up.
- Both settings are the app's, and outlast the organization that people signed up into. When that one has ended, was removed or has closed the app, sign-up is off and the row stays, with no organization in it. Turned on again it makes another one, and the same people are kept out.
- Whoever is signed in and has an address at none of the domains is led to where they sign in, to show another one. Only an address that an organization gave them stands there: nobody adds one by themselves.

**An agent that lets in somebody from outside** waits for a person, whichever way it does so: by a yes to the asking, by access given to them or to a group that they are in, or by putting them into a group that has some. The risk is `lets_in_stranger`. A person who does it themselves is not asked again. Once somebody was let in they are a stranger no more. When it was done at the machine the mark stays, so an agent can be asked once more. Where the same change is about colleagues too, only those from outside are said to be so, and the title names one of them, with the app or the group. Where they get an app by a group that they were in before, it names nobody and no app: the yes says that somebody from outside is let in, and its page lists them.

**Many at once** is a command alone, `hallkeep access-request decline --domain bad.example`, some 70 lines. It says no to each by the route that is there, so the log has every one, and only to whoever signed up by themselves: somebody who was invited from that domain stays in the list. The console has no button for it.

**On the heap now:** the steps of a plan and the weighing of a change. Together they came to more than a thread's 2 MiB of stack in a build for tests.

**Checked with:** the tests at R57, and 28 deciding lines broken by hand, each of which turns a test red.

**Not checked:** the pages and the console in a browser, here; how long the list of who waits takes with thousands in it.

## Result of part 7

What somebody agreed to as they signed up (0086). Where the app, or its organization for it, has an address for terms, the last page says beside the button "By signing up you agree to the terms of Northwind Dental, linked on this page", and pressing it writes down the person, the app, both addresses as they stood on that page, and when. Without one nothing is said and nothing kept, also when there is a privacy notice. What stood at the addresses that day Hallkeep does not know. It is the same where they make an organization of their own and where they go into one that they are invited to; the page on which they choose between those says nothing of it, as nobody is signed up by it.

- **It holds what the server read, not what the form says.** The page sends back where the links stood on it. Where that is not where they stand now, nothing is done: the page is shown again with a line that says so, and a passkey is not made before they have loaded it.
- **The app's organization keeps it,** since the terms are theirs, also when whoever signed up belongs to a customer of it. It stays when they leave, and when the app is removed. It goes with that organization, 30 days after it ended.
- **A name that is taken out (34e) leaves it as it is:** it holds no name and no address of theirs, only their id. **The report on somebody who left says nothing of it,** since leaving ends nothing of it.
- **The pages of signing up have the app's look now,** which they had not: the colour and the links on the side of the question.

**Not there:** nothing reads it yet, neither API, command nor page. Whoever accepts an invitation by its letter is not asked, only whoever signs up.

**Somebody who asks what was kept of them** reads nothing in Hallkeep, and the organization that owns the app cannot ask either. Whoever runs Hallkeep reads it in the database, in `agreements`, by the person's id: the app's id, the two addresses and when. It stays as long as the app's organization does: nothing removes it sooner, neither the log's keeping time, their leaving, their name being taken out nor the app's removal.

**The smallest reading that would serve the app's owner,** still to be built: a list on the app, for whoever looks after it, with the person's id, both addresses and when, by one route and its command (about 150 lines). A line in a log would not do in its place: the log is that of the organization that they came into, which where each makes their own is not the app's, and it lasts only as long as that organization keeps its log.

**Checked with:** `agreed` in the program's sign-up tests, and `sign-up.spec.ts` with a passkey in Chromium.

## Result of part 4a

What the store does where whoever signs up makes an organization of their own, as its owner (0059). Nobody can turn it on yet: the pages are part 4b-1, the API and the command part 4b-2.

- **The setting is asked in the change that makes the organization,** and so are the domains. Before, the store made one whenever a page would have asked for it. Whoever changes the setting waits only for those who are signing up at that moment. All who come later wait behind the change, and find what it has set.
- **Turning it on takes the maker's word that the app keeps its customers apart by `organization`.** Whoever was ended at one customer can make their own, and the app knows them by the same id in both. The word is asked for each time that it is turned on, and the page of a yes shows it. A person always has to say yes to an agent that turns it on. Waiting for a yes cannot be turned on with it: nobody would be there to say it. What was set about that before does not hold meanwhile, and does again when it is turned back. The log and the page of a yes say so each time.
- **The log of the app's organization says of a new customer whether whoever made it had the app before** at another customer that they left or were ended at: they could open it when their membership ended, or had opened it before. That is read from the report on their end, which stays for as long as the log is kept. Of somebody who only belonged there it says nothing. It says nothing either where that report could not be read or written in time, is older than that customer keeps its log, or where the customer itself has ended. So its silence does not say that they never had the app. It does not say at which customer.
- **What such an organization makes is of its kind.** Every customer of an app of its own counts for the app that the first one came by. An organization like this cannot turn on that whoever signs up to its apps makes one of their own. They can go into one for all.
- **The one organization for all is kept** when it is turned on. Nobody goes into it meanwhile, and it goes on when it is turned back. When it has ended, or is gone, that changes nothing for those who make their own.

**The limits,** each in one place, in `core/src/sign_ups.rs`:

| | |
|---|---|
| Customers of one app that one person makes, or that are made with one address. Those that have ended count until they are removed, 30 days later | 10 |
| Letters a day of all such customers of one app together, and of all that these have made | 1,000 |
| Letters a day of one of them, to its own people and to the owners of customers that it makes | 125 |
| Letters that each has when all together have none left, only where somebody made it by signing up and not where one of these made it. That holds while fewer than about 50 new customers use theirs in a day, when they come spread over it. At one moment it is 25 | 20 |

The limit of the app's own organization on letters for more customers does not hold for these. The letters count in `tries`, which is why it is 500 at once and one more each 173 seconds: in the worst day 1,000, and with those that each has always up to 1,500. An admin whose letter is held back reads that it is, when the next can go, and that the link can be passed on by hand.

**Not there yet:** whoever had the app at a customer that has closed it since is not told of as having had it.

**Checked with:** the tests at R52 and R57, and 46 deciding lines broken by hand, each of which turns a test red.

## Result of part 4b-1

The pages for an app where each makes an organization of their own, and what the store does behind them. **No route turns it on yet:** that is part 4b-2, with the API, the command and the maker's word.

- **The last page asks what their organization is called,** beside their own name, and says that the app's organization sees that title and who there uses the app. Somebody who is signed in reads the same, with the address that it will show as theirs. Whoever has the app already can make one more, by a link of its own on the page that says so.
- **Whoever is invited chooses first.** Whoever has shown an address that customers of the app have invited, with the app, reads of all of them on a page before the last one, up to ten with the oldest first, and "Make an organization of my own" stands beside them. None is the main button. Anybody can make an organization, call it as the app's own is called and invite whom they like. So each says that it is a customer of the app, and who invited, as far as the letter says it: a name that could be read as a link is left out, and by the app's key it is "through" the app. Above them stands that nobody has checked these names, who sees what, and to join only if they expected it. Where there are more than ten, the letters of the others are named. The page of the letter says the same of the name. Nothing of it is said before the address is shown to be theirs. An invitation lets in by nothing else: not by one without the app, one that is over, used or taken back, or one whose maker can invite no more, and not whoever was ended there and is signed in.
- **The button says which organization the page named.** Where that is another one by then, since the setting has changed or the invitation is over, nothing is done and the page is shown again with a line that says so. A passkey that is made on the way holds to the same.
- **An app that names an organization** gets nobody there by signing up, as before, and nobody makes their own in its place, since the app would turn them away. The page says that somebody there can invite them, and that whoever wants to start with one of their own opens the app from its first page.
- **An app that is removed while somebody presses the last button** reads as one that is not open.

0061 is the index by which an invitation is found, by address and app: among 100,000 that are open it takes under 0.1 ms.

**Chosen here:** how many somebody has made already is said to whoever is new only at the last button, and to whoever is signed in on the page before it. Only the invitation to a customer's first owner and those by the app's key carry the app. A colleague whom an admin there invites by hand is not told of that one yet, and has the letter. Nor is it said who invited where an agent did, or whoever runs Hallkeep, as in the letter.

**Checked with:** the tests at R57, and 31 deciding lines broken by hand, each of which turns a test red.

The pages of somebody new were walked through in Chromium, at the width of a phone and of a desk, light and dark, with axe.

**Not checked:** the page of somebody signed in who makes their own, in a browser; a screen reader; other browsers.

## Result of part 4b-2

**An app can now have each who signs up make an organization of their own:** `hallkeep app sign-up notes --own --keeps-apart`, or `own` and `keeps_apart` at `POST /api/v1/organizations/{organization}/apps/{app}/sign-up`. No tool over MCP does it: an agent uses the command or the API.

- **It takes the maker's word** that the app keeps its customers apart by the claim `organization`. Without it the refusal `has_to_keep_apart` says why and what to do. The word is asked for each time that this begins to hold, also when signing up is turned on again, and is not kept. It is asked for by nothing else that changes who can sign up.
- **An agent waits for a person,** whatever its organization lets agents do, and the page of the yes shows the word and what comes of it when it is not true.
- **Whoever signs up owns their organization, so they can give themselves every role that the app has.** The refusal and the page of the yes say so and name the roles, up to ten with how many more there are, and `GET` of the same address has them as `roles` and `more_roles`. A role that is added between asking and the yes, or is called something else by then, makes the page be read again, also one that it only counts. While this is on, the answer that adds a role or changes one says that it is for the taking too (`role_for_the_taking`), and so does the page of the yes to a file with one. A role that only the app's own organization can give is not there: an app with roles for its own staff looks at the organization as well.
- **`keeps_apart` as false is refused while each makes their own,** with the two ways to turn that off. It would go on otherwise.
- **It does not go together with waiting for a yes** (`nobody_says_yes`), and an organization that somebody made by signing up cannot turn it on (`made_by_signing_up`).
- **No owner is asked for,** since whoever signs up is one. Going back with `own` false asks for one, where no organization for all is there yet.
- [The guide for makers](../apps/README.md#customers-who-sign-up-by-themselves) says what the app has to do for it.
- **What the pages say:** where the app named an organization, whoever is invited already is sent to the letter. Whoever has made ten is told that one that has ended counts for 30 days more. Where somebody names an organization of their own, they read that a colleague's invitation opens by the link in its letter: only one by the app's key, or to a customer's first owner, is offered there. A page that says that nobody can sign up, or not with that address, no longer offers "Go to my apps", also not to somebody who has some.
- **Once an invitation is chosen,** the last page says again that nobody has checked the name. A long name without a space no longer pushes the other buttons out of sight.

**Checked with:** the tests at R57, and fifteen deciding lines broken by hand, each of which turns a test red.

**Not checked:** an app made with the library that signs people up like this, from end to end. A file and the console came with part 4b-3.

## Part 5 on paper (2026-12-29)

1. **Where:** a line on the app's page beside "How its sign-in looks", for whoever may manage apps, and a page of its own that it opens (`app-sign-up.<id>`), as the look has.
2. **What the page says first:** who can sign up (nobody; anybody with an email address; only addresses at these domains), what they get (a place in *Customers of Notes*, not in the app's own organization, and Notes at once or after a yes), and what a flood costs: each new person takes a letter, and when many letters go out that nobody answers, nobody new can sign up for a while. Whoever is in signs in as always.
3. **Off:** one button, **Let people sign up**, with the owner's address above it the first time, filled in with whoever presses. **On:** one button that stops it, which touches nobody who is in.
4. **Under "Advanced", closed:** only addresses at these domains, and new people wait for a yes. Before it is turned on they can be chosen too, and go with the same press.
5. **"Each a customer of their own"** has its place above the owner, and is not there until the API has it. What the API says and the page has no place for is named, and is never sent.
6. **Two admins:** only what somebody changed is sent, held to the version of the app, which goes up with each change of sign-up as it does with one of the look. So the two routes that are there take `If-Match` and give a version. When one has turned it off meanwhile, a form of the other's that is still open does not turn it on again by being saved.
7. **File:** `[apps.notes.sign_up]` with `open`, `domains` and `waits`. What it does not say stays. An export has it once anything was ever set, and has each app without it as before.
8. **A file does not make the organization:** `open = true` where there is none is refused, with the command that does it once. The same where each makes their own, which takes somebody's word each time. A file never changes that setting.
9. **What a plan lets in** is said in the plan, and waits for a person where an agent applies it, by the same entries of the log as by the API, also where agents do without. Turning it off goes at once. A plan that turns it on needs the mail server too.
10. **Not in it:** the operator's limits and lists, who waits (which has its page), terms and privacy addresses (the look's).

## Result of part 5

**The console:** each app's page says who can sign up to it, to everybody who can see the app. Whoever may manage apps goes on from there to a page of its own, as on paper: who, what they get and what a flood costs stand first and follow what is chosen, the owner's address the first time, one button, and domains and waiting under "Advanced".

**The file:** `[apps.wiki.sign_up]` with `open`, `domains` and `waits`, in `export`, `check`, `plan` and `apply`. The plan warns when strangers will be able to sign up (`strangers_sign_up`), and when the last domain goes, so that any address counts (`any_address_signs_up`). Refused are `open = true` where nobody owns an organization for them yet (`sign_up_by_hand`), `waits = true` where each makes their own, and a plan that turns it on without a mail server, at the plan and when it is applied.

**The API:** no new route. The answer to `GET`, `POST` and `DELETE /apps/{app}/sign-up` has `version` and an `ETag`, and `POST` takes `If-Match`. Each change moves the app's version, so whoever has the app's settings open is told of it as well. `DELETE` takes none on purpose: whatever somebody else has set, nobody new is to get in.

**Two admins at one page:**

| Meanwhile the other | What happens |
|---|---|
| changed another setting | Both stay |
| changed the same one | Nothing is sent until one of the two is chosen |
| turned it off | Saving says so, and it stays off |
| turned it on, for more people | The press says so and changes nothing |

**An agent's file** that lets more people in waits for a person, also where agents do without, and so does one that turns it off and widens it in one go. Turning it off alone goes at once.

**Broken by hand, and red:** the store's look at the version, and the page's guard against turning it on again (without it the form did just that).

**The first time with a file** goes: `open = false` with the domains and applied, turned on once by hand, then `open = true` (first round). The refusal said to turn it on by hand first, which opened the app to every address until the file was applied.

**Taking off the last domain** while people can sign up says above "Save" that anybody can from then on.

**Left as it is**

- The line on the app's page asks for itself. In the app's own answer it would be no small thing: whether sign-up is on rests on the customers' organization too, which is there, made for this app and not ended, and that would be worked out for every app in every list.
- A command, or a call without `If-Match`, is held to nothing, as everywhere.
- An operator's limits are not on the page: the API does not say them.

**Not checked:** the page with a screen reader, and the console against a server without a mail server (its answer was put in by the test; the API's own is tested by itself).

## Result of part 4b-3

**A file and the console can say now that each makes an organization of their own,** by the same rules as the API and the command. Points 5 and 8 on the paper of part 5 are other than they stand there: a file does change it.

- **The file:** `own` and `keeps_apart` in `[apps.wiki.sign_up]`. Without the word it is refused each time that `own` would begin to hold (`has_to_keep_apart`, with the app's roles by name), and `keeps_apart = false` is refused while it holds. Nothing is to be done by hand first, since nobody has to own anything. `own = false` where there is no organization for all is refused as `sign_up_by_hand`. With `open = false` beside it that is done: a plan stops signing up before it changes the rules (first round). An organization that somebody made by signing up has it refused at the plan (`made_by_signing_up`).
- **The word stays in the file for as long as somebody leaves it there,** and so it is given again when that file turns it on once more. An export leaves it out.
- **The plan** says to whoever applies it by their own word what the page of a yes says to a person whom an agent asks: `each_makes_their_own` with the roles by name, and `role_for_the_taking` for each role that it adds or calls something else while this is on.
- **The yes to an agent's file** counts also for a role or an app that is new by the same file. A role that is only called something else is told there too.
- **The console:** "Where they go" stands above the owner, with one organization for all or one for each. For each it shows the roles and a box for the word, asks for no owner and hides waiting for a yes. Without the box ticked nothing is sent as said, and the refusal stands at it. Back to one for all it asks who owns that, where there is none.
- **The command** prints the roles and what follows from them each time that it shows this to be on.

**Broken by hand, and red:** fourteen lines. In the file: the word, the word again when it is turned on, whoever signed up, `keeps_apart = false`, no owner, waiting for a yes, a role with another title. Under the lock: the word, a place to go into, and that a rule alone turns nothing on. Where the organization came from. In the console: the word as it was ticked, waiting that goes out with it, and a tick that outlives the choice.

**Left as it is:** a role that somebody adds while a person has the console's page open does not make them read again, since a role does not move the app's version. The answer to whoever adds a role after it says so.

**Not checked:** the page with a screen reader.

## 41a. The list alone, ahead of 40 (2026-12-27)

`crates/sign-up`, which nothing uses yet, with no page, table, route or setting. **Owns:** that folder, `scripts/throwaway-domains`, its line in `crates/hallkeep/tests/dependencies.rs`, refusal R46. It was to have a sum for the browser as well, which was built, measured and left out.

## Result of 41a

**There is no sum in the browser, and none is to be built** (decided 2026-12-27). It costs a script a few cents for ten thousand sign-ups, and nothing when it says that it has no script and comes from many networks. It would cost whoever has an old phone some six seconds, and Hallkeep a script and a refusal to keep. What holds a script up, and what 41 is built on:

1. a letter with a code, to an address that it can read, before anything is kept;
2. limits by network and by the address's domain, since a domain of one's own costs a few dollars and has any number of addresses;
3. waiting for a yes, or only certain domains, where an organization wants that;
4. a place for a captcha of the operator's choice, for whoever is attacked all the same.

Should somebody ask for a sum one day: commit 740e97aa has the last one, whole, with its script, tests in a browser and what 41 would have had to do.

**What the sum cost.** The server drew one of 1,000 numbers and worked out PBKDF2 of it with 5,000 rounds, which browsers have built in, and the browser tried the numbers in turn.

| Who | Measured | A sum in the middle | At most |
|---|---|---|---|
| Server, to make one | 2,600 a second on one core | 0.4 ms | |
| Server, to check one | 1.1 million a second on one core | 0.001 ms | |
| Browser on this Mac (M3 Ultra, Chromium in a container) | 11 million rounds a second | 0.3 s | 0.4 s |
| The same with 0.3 of a core, about an old phone with instructions for SHA-256 | 3.1 million | 1.0 s | 1.6 s |
| The same with 0.1 of a core | 1.0 million | 2.5 s | 5.3 s |
| Chromium for another kind of processor, translated, with 0.3 of a core: about an old phone without those instructions | 0.7 million | 5.8 s | 8.4 s |
| Script, on one core of this Mac | 13 million | 5 a second | |
| Script, on all 28 cores while other work ran | 220 million | 88 a second | |
| Script, on one graphics card (RTX 4090) | 8,857 million, as others published it | 3,500 a second | |

Each browser's row is 21 sums. Ten thousand sums are 25,000 million rounds: half an hour of one core, some 2 to 5 cents at 4 cents an hour for a core (assumed) that is up to twice as slow as this Mac's. On the graphics card it is 3 seconds, at the 46 cents an hour that such a card cost in the middle of 17 offers in December 2026, or 0.04 cents.

**No phone was measured.** What stands for one is calculated: a Cortex-A53, which most cheap phones from 2015 to 2020 have, takes 2.4 cycles a byte with instructions for SHA-256 and 15.5 without (OpenSSL's own table), which at 1.4 GHz makes some 4 and 0.7 million rounds a second.

**A larger or another sum does not help.** Ten times as much is a minute for the old phone, and half a cent for the script. Work that needs memory narrows the gap by four to five times, and is cents all the same: the card does 7,100 scrypt a second with 16 MiB each (published), Chromium on this Mac 40, in a library written in JavaScript. For that every page would carry the library, a phone would need the memory, and a sum would cost the server 27 ms to make. Argon2 needs WebAssembly, which our policy for scripts forbids.

**The list**

- It is that of `disposable-email-domains` on GitHub, 12,730 domains at 5eb01f8 of 2026-12-26, in the public domain (CC0 1.0), which PyPI uses too. People look after it and ask for a picture of the service with each new domain. The larger lists are gathered by machines. It adds 190 KB to the program and no memory of its own.
- **Upkeep:** `scripts/throwaway-domains` takes a newer one, or the one at a commit that is named, and says what came and what went. It stops when one in twenty is gone. Somebody runs it before a release.
- Apple's, Firefox's and DuckDuckGo's addresses that pass letters on are not on it (a few smaller services of that kind are), nor are the large mail services, and a test holds that at each update.
- **It is off until the operator turns it on** (decided 2026-12-27). A line `*` takes in the list that ships, `bad.example` adds a domain, also without the list, and `!good.example` takes one out. The nearest domain counts, so a line says something of all below it too.
- It stops whoever does not think about it. A domain of one's own is on no list.

**Checked with:** the tests of R46, and every mutant of the crate, which are all caught but one that only makes the search slower.

**What 41 has to do**

| | |
|---|---|
| Asking | Before the address is looked up. The refusal says that letters to that address reach nobody for long, and to give one that they keep |
| Setting | One for the operator's lines, read with `Throwaway::with` when the program starts. Without it nobody is turned away for their domain (`Throwaway::default`). Its faults name the line |

**Not checked:** how many real people have an address at a domain on the list.
