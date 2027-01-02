# Hallkeep

A login server: it knows who people are, signs them in, and tells apps who they are. It serves a company's own people (company login) and the customers of apps a company builds (app login).

## Language

### Who

**Person**:
A human who signs in. One person is one record however many organizations they belong to.
_Avoid_: User, account, identity

**Organization**:
The boundary everything belongs to: its members, apps, rules and look. For company login it is the company; for app login it is a business that uses the app. One that has **ended** is shut like an app that is off. For 30 days whoever runs Hallkeep can bring it back, and then all that it had is removed.
_Avoid_: Tenant, realm, workspace, company (for the record)

**Short name**:
What something is called in addresses and commands, such as `wiki`. That of an organization is unique in the installation and public: anyone may learn that one is in use. Its title is not, and is told only to those it deals with, among them whoever begins a sign-in to one of its apps.
_Avoid_: Slug, handle, key

**Title**:
What people read for an app, a group or an organization, as a name is for a person. Both are kept by one rule, without anything in them that a reader does not see.

**Membership**:
A person's place in one organization, holding their roles there. Ending it ends their access through that organization and leaves the person's other memberships alone.
_Avoid_: Account, seat

**Group**:
A named set of an organization's members, used to grant access to several people at once.
_Avoid_: Team, department

**Outside id**:
What another system calls a group, when that system says who is in it. It stays when the group gets another name.
_Avoid_: External id (but for the field of the API)

**Role**:
What a member may do, inside Hallkeep or inside one app.
_Avoid_: Permission (one thing a role allows)

**Admin**:
A member whose role lets them change their organization's settings, members and apps.

**Owner**:
An admin whom only another owner can change. An organization always has one.
_Avoid_: Superuser, root

**Auditor**:
A member whose role lets them read all of their organization and change nothing.

**Helper**:
A member whose role lets them read all of their organization, and start a **recovery** for someone else. They never see its link.
_Avoid_: Support, help desk

**Operator**:
Whoever runs the installation: its machine, database and updates. An operator need not belong to any organization in it.
_Avoid_: Admin, superuser

**Agent**:
A program that acts through the API, tied to one organization and one role, and named in the audit log. It stays the same agent when it gets a new **key**.
_Avoid_: Service account, bot, machine user

**Key**:
The secret an agent or a script shows the API. It belongs to one agent and has an end date.
_Avoid_: API token, access token (OAuth's word for something else)

**Installation**:
One running Hallkeep with its database, holding one or more organizations.
_Avoid_: Instance, server (for the whole)

### What people sign in to

**App**:
Anything a person signs in to through Hallkeep, bought or built.
_Avoid_: Client (OAuth's word), service provider or SP (SAML's words), application, service

**Connection**:
How an app and Hallkeep talk about a sign-in. It is one of **OIDC**, **SAML** or a **front check**.
_Avoid_: Provider, integration

**Front check**:
The connection for an app with no login of its own: a proxy asks Hallkeep about each request before the app sees it, and shows the key that it has for this one app.
_Avoid_: Forward auth, proxy provider, outpost

**Template**:
What Hallkeep already knows about connecting one well-known product, so that an admin fills in only what differs: its **blanks**, such as the app's own address. An app that one made is an app like any other, and nothing ties it to the template afterwards: a file that names one counts it when it makes the app, and never after.
_Avoid_: Integration, catalog entry

**Test sign-in**:
Someone who looks after an app opening it as themselves without anything coming of it: what the app asks for, whether it opens for them, and what it would be told.
_Avoid_: Dry run, simulation

**Explanation**:
What happened when somebody opened an app, or what would: the steps in order, where it stopped, why, and the fix. It is told from the audit log and the decision, and is kept nowhere itself.
_Avoid_: Diagnosis, trace

**Fault**:
Something wrong with what an app sent, such as an address that it does not have here. Why a person is not let in is a reason, and never a fault.
_Avoid_: Error, misconfiguration

**Reference**:
The short number that somebody is shown when something stops them, and an app when it is refused. It finds the entry in the audit log, and opens nothing.
_Avoid_: Trace id, correlation id

**Access**:
Whether a member may sign in to an app, granted to them directly or through a group.
_Avoid_: Assignment, binding, policy

**Request for access**:
What a member sends who was turned away from an app and asks to be let in, with a few words why. An admin says yes, which gives them access, or no. It is over after 30 days. What the person sees of it says only that they asked, and what the answer was. Whoever is given access while they wait has a yes, whichever way it was given. A yes stands on their pages until they open the app, or for 7 days; and each answer goes to them in one letter.
_Avoid_: Access request ticket, approval (which is a person's yes to what an agent wants to do)

**Admission**:
That a member was let in to an app and has not lost access since. Their sign-ins to the app rest on it and are over when it has ended; access given back makes another.
_Avoid_: Access (which is what they may do, whether or not they ever came)

**Offer**:
An organization's wish to open one of its apps to another organization. It takes effect when an admin there says yes.
_Avoid_: Sharing, invitation (which is for a person)

**Customer** (of an app):
An organization that was made for one app, by a sign-up or by whoever has the app, and has kept it open since. One that an app was opened to by an offer is none.
_Avoid_: Tenant, client, account

**Launch address**:
Where a person's own page of apps leads for an app.
_Avoid_: Home page, app URL

### Signing in

**Company login**:
The use in which an admin adds the people, who are the company's own, and they sign in to the apps the company uses.
_Avoid_: Workforce identity

**App login**:
The use in which a developer's app sends its own customers to sign up and sign in.
_Avoid_: CIAM, customer identity

**Sign-in**:
One act of proving who you are, from the first screen to a session or a refusal. The pages on the way say last under their question this server's address as it was stored, and then which app it is and which organization that belongs to. Hallkeep's words and the address come first and whole, before anything that somebody else wrote, and what somebody else wrote is set apart by how it looks, so that no title can pass for those words.
_Avoid_: Login (for the act), authentication flow

**Sign-in method**:
A way to prove who you are: a passkey, a password with a second step, an emailed code, or an outside login.
_Avoid_: Factor, authenticator, credential

**Outside login**:
Another login server whose word Hallkeep takes for who a person is, such as a customer's own company login. An owner or an admin tries one by going there and back with an account of their own, and nothing comes of that but that it was tried.
_Avoid_: Identity provider or IdP, upstream, source, social login

**Proof**:
What a session holds for each sign-in method that was completed in it: which one, when, and for which organization. What an outside login proved also names that login, and is worth nothing once the login is removed, turned off or changed.
_Avoid_: Factor, assurance level

**Rules**:
What an organization asks of whoever opens its apps or its console: which sign-in methods count, whether a second step is needed, how long someone may be away, and how long a sign-in counts.
_Avoid_: Policy, authentication policy

**Step up**:
Proving something more in a session that is already open, because an organization's rules ask for it. It makes a new session with the proofs of the old one.
_Avoid_: Elevation, re-authentication

**Full sign-in**:
A session in which a person has proven, by means of their own, all that their organizations ask of them. It takes one to change how they sign in.
_Avoid_: Elevated or sudo session, fully authenticated

**Recovery**:
How a person who lost their sign-in methods gets a new one, always through their own verified address.
_Avoid_: Reset (an admin cannot reset another person)

**Pending request**:
What someone was on their way to when they were asked to sign in, kept until they are there. Only the browser it was made for can go on with it.
_Avoid_: Return address, flow, transaction

**Try**:
One attempt at something by someone who has not shown who they are, such as a password, a code or a link. Tries are counted, and after too many the next one has to wait.
_Avoid_: Login attempt, rate limit hit

**Throwaway address**:
An address at a service that gives one to whoever opens its page, for a few minutes. Hallkeep knows them by their domain, from a list that comes with it, which the operator turns on and can add to. Those of Apple, Firefox and DuckDuckGo, which pass letters on to an address that somebody keeps, are none.
_Avoid_: Disposable, temporary or fake email

**Session**:
A person's signed-in state with Hallkeep in one browser. An app keeps a session of its own, which can outlast it.
_Avoid_: Token

### Joining and leaving

**Invitation**:
An admin's offer of a membership, which becomes one when the person accepts. It is made to an address, and its link works once, for whoever has it, for as long as whoever made it may still give what it gives. When they may not, it is **suspended**: its link does nothing and its letter is not sent, until somebody sends it again.
_Avoid_: Invite (as a noun), sign-up link

**Look**:
What an organization, and each of its apps, shows of itself on the pages of the way in: one colour, a **line of text**, links to help, terms and privacy, and a **picture**. An app's stands over its organization's, part by part. On the side of a page where somebody types or presses, only the colour is seen, and a page that decides about Hallkeep itself or says that something is wrong has none of it. A look says nothing of who is asking: the last line of the page does, and only Hallkeep writes that. A configuration file holds all of a look but its pictures.
_Avoid_: Theme, branding, white label

**Line of text** (of a look):
What an organization says in its own words on the sign-in pages, quoted under its name so that nobody takes it for Hallkeep's: one line of at most 120 characters, with nothing in it that could be read as a link, an email address or a number to call. It can say anything else, so an agent's waits for a person.
_Avoid_: Message, Welcome text, Banner, Tagline

**Picture** (of a look):
What an organization or an app shows of itself on its sign-in page, and one more for a dark screen. What was sent is read and its dots are drawn anew as PNG, so nothing but what can be seen is kept: no text, no place a photo was taken, no code. SVG is not taken. A photo, which would be too much to keep as PNG, is made smaller. An app's two stand over its organization's together: an app with a picture of its own never shows the organization's on a dark screen. Whoever knows the organization and the picture's name can fetch it, as the page does before anybody is signed in, for as long as a look names it. A configuration file holds none, and applying one leaves them.
_Avoid_: Logo (a picture need not be one), Image, Upload

**Address** (of a person):
An email address in plain letters, the only way Hallkeep keeps, compares and shows one. A domain in another alphabet is written as `xn--`, however it was typed, and before the `@` no letter of another alphabet is taken. So no address looks like somebody else's.

**Verified address**:
An address that is known to be a person's: a link or a code that Hallkeep itself sent there came back, or the operator **vouched** for it. Only such an address is told to apps, and only the one that the organization shows through which the person came, once they have **said** to that organization that it is theirs: by joining with it, or on the page that asks. Whoever writes another address ends that. "Not now" on that page is no word either way: the app is told no address, and does not have them asked again while they stay signed in. The address that an organization shows of a member proves nothing by itself.
_Avoid_: Confirmed email

**Vouch**:
To take the operator's word, at the machine itself, that an address belongs to the person who gave it, or of whom the only organization that they belong to shows it. No admin can, because it counts in every organization. It can be taken back, and for an address that the person never gave it ends when they join another organization.
_Avoid_: Confirm, approve

**Departure**:
The report on somebody who left: what they had, what ended with it, whether each app was told, and what is left to do by hand. Hallkeep makes it in the change that ends the membership and keeps it for as long as the audit log. The same report can be had before, of what would end.
_Avoid_: Leaver report, deprovisioning

**Offboarding**:
The one action that ends a membership, the sessions that rest on it, and, where an app has provisioning, the person's account in that app. It reports each app where something is left to do by hand.
_Avoid_: Deactivation, deletion

**Provisioning**:
Creating, changing and removing people's accounts inside an app from Hallkeep, before or without a sign-in. SCIM is the standard for it.
_Avoid_: Sync

**App account**:
The record an app keeps of a person on its own side. It is the app's, and it can outlive the person's access.
_Avoid_: Account (alone)

### Running it

**Console**:
The pages where admins run their organization.
_Avoid_: Admin UI, dashboard

**Issuer**:
The one permanent public address of an installation, which apps know it by and check.
_Avoid_: Base URL, domain

**Profile**:
The address of an installation and a key for it, saved on someone's own machine for the `hallkeep` command. It is nothing the installation knows of.
_Avoid_: Context, config

**Setup link**:
The address, printed at the machine itself, at which the first organization and its owner are made. It works once, and not at all once that has been done.
_Avoid_: Bootstrap token, first-run wizard

**Recovery link**:
The address, printed at the machine itself, with which an owner who lost their passkeys makes a new one. Using one ends their others. For everyone else, and for an owner with a verified address, there is **recovery**.
_Avoid_: Magic link, reset link

**Key ring**:
The secret, kept outside the database, that opens what the database holds encrypted. It holds one or more **ring keys**; the newest encrypts, any opens.
_Avoid_: Master key, cookie key

**Signing key**:
What the issuer signs with, so that an app can tell a token is Hallkeep's. One is active; the next is published before it signs, and a retired one until what it signed has ended.
_Avoid_: Key (alone, which is an agent's), certificate

**Job**:
Work that is done after the answer, and again when it fails, such as sending a letter or telling an app that someone signed out.
_Avoid_: Task, queue message

**Letter**:
One mail that Hallkeep sends to a person.
_Avoid_: Notification, message

**Configuration file**:
Text that says how part of an organization should be set up. What it sets is **managed**, and the console says which file manages it.
_Avoid_: Blueprint, manifest

**Plan**:
The exact changes applying configuration files would make, worked out by the server before anything happens.
_Avoid_: Diff, dry run

**Approval**:
A person's yes to a risky change an agent has asked for. Without it the change does not happen. Until then the change **waits**, for a day at most.
_Avoid_: Request (which is an app's), review, permission

**Agent let in**:
An agent that came to be when a person said yes to a program on a page of Hallkeep. Its key is seen by nobody: the program gets tokens that stand for it at the address for agents, and nowhere else. It does no more than that person may.
_Avoid_: Connected app, integration, authorized client

**Text by others**:
What a person or an app wrote, such as a name or a title, on its way to an agent. It is marked, and is data.
_Avoid_: User content, untrusted input

**Audit log**:
The record of what changed and who signed in or was refused, with who did it and when.
_Avoid_: Events, history
