# 2. Everything belongs to an organization, and a person can belong to several

Status: accepted, 2026-12-23

## Context

A company running its own login has one organization and could do without the idea. App login cannot: each business using an app needs its people, rules and look kept apart from the others'. Adding that boundary to a finished server means revisiting every table and every query, and one missed query shows one customer's people to another.

## Decision

Memberships, groups, apps, access, rules and look belong to exactly one organization from the first table on. A company running Hallkeep for itself is an installation with one organization. A person is the exception: they are one record in the installation, and belong to organizations through memberships, each with its own roles.

## Consequences

- Every query for something an organization owns names the organization, and tests prove that one cannot read or change another's.
- Someone who consults for two companies in an installation signs in once and has different roles in each. Offboarding them from one leaves the other alone.
- An organization's admin sees and ends memberships. They cannot delete a person who has others, nor learn that those exist.
- An installation with one organization never shows the idea on screen until a second one is made.

## Alternatives considered

- **People inside organizations**, as Keycloak's realms do it: the walls are simpler, and a person in two of them is two people with two passkeys.
- **One installation per organization**: the strongest wall, at the cost of a program and a database for each customer of an app.

## Amended 2026-12-23: what a person shared by organizations means

- **An app belongs to one organization and can be opened to others.** In app login the app's customers are other organizations, so an app has a list of organizations it serves. Access is granted inside the organization the member belongs to.
- **No admin can take over a shared person.** An admin cannot reset someone's passkey, set their password or change the address they sign in with, because that would let an admin of one organization into another. An admin can start a recovery, which goes to the person's own verified address. An operator can do more, from the machine itself, and it is written in the audit log.
- **The id an app receives for a person belongs to the organization that owns the app.** Two organizations cannot find a shared person by comparing ids. That id never changes.
- **Ids are made by the server.** Another server let callers choose them, and that allowed taking over records across organizations. A customer's own id goes in a field for it.
- **The database is the second wall.** Queries run in a transaction opened for one organization, and row level security refuses rows of any other. The program refuses to start with a database role that skips it.

## Amended 2026-12-23: whom the database shows a person to

- **An organization never reads the record of a person, their addresses, their sign-in methods or their sessions,** also not of its own members: when they were made, and what is in them, would tell that the person belongs to others. A membership holds the name and address that its organization is shown.
- **Making a membership, or beginning an ended one again, takes both.** It is refused unless the transaction names the organization and the person. An organization alone could otherwise make anybody its member and read what follows from that.
- **An organization that an app is opened to** reads the app, its roles, and that the app is open to it. The connection with its secret, and which other organizations use the app, stay with the owner. The owner does not see who in the other organization has access.
- **What an organization is called is told to another only by its own yes.** Whoever offers it an app knows its id and learns no more from a no. After a yes they know its short name and title as they were then, and not what it is renamed to.
- **That a short name is in use is no secret.** An organization's short name is public and unique in the installation, so choosing one that is taken is answered with `name_taken`. Its title is not told.
- **What an admin can bring about counts within their own organization, and only until the person says otherwise.** An address counts in every organization, and an app may take whoever has it for the same person. A link shows it only when the installation's own mail server sent it, to somebody new. Even that shows who reads the mailbox and not whose it is: an admin can invite a mailbox of their own and pass the link on, and nothing tells that letter from another. Whoever has the mailbox gets in as them, which in the admin's own organization is little more than they could do before. So at the moment at which it begins to open another organization, the person decides. Whoever signs in here already and joins one is asked about everything that lets somebody in as them and that they did not show in this sign-in: every other passkey, the password, the second step, every other address that counts. How each came about is not looked at, since an admin found a new way each time that it was. What they do not say is theirs stops working in the same change, and whoever got in with it is out (2026-12-26). A link that was passed on by hand, or went through a mail server that an organization named, proves nothing, and neither does one that someone who is here already accepts: whoever has the mailbox could have passed it on to them. Otherwise it takes a code that the person types, or the operator's word. That is not taken for an address that only an organization shows of somebody who belongs to others too, since its admins could have the operator open those to them (added 2026-12-25).
- **A mailbox shows that somebody reads it now, and not who they were.** So nothing that is mailed opens a person who belongs to no organization any more: whoever is invited at such an address signs in as they did before, or joins as somebody new, with ids of their own in every app, and takes the address over (added 2026-12-26).
- **An app is told the name and the address that the organization shows through which somebody came,** the address only while it is verified for that person, and otherwise none. No other address of theirs is told in its place, whatever they have shown elsewhere: the organization would learn from its apps an address that the person uses with others. The page of their apps and the one about how they sign in say when it is none (added 2026-12-25).
- **No answer to an admin depends on whether an address is known elsewhere,** and the page behind a link says it only when the letter came from the installation itself, to whoever reads what comes to that address (added 2026-12-25).
- **Whoever answers a request for access is told whether the asker has shown the address to be theirs,** since a name alone is what somebody typed. It is told only of the address that they joined with. Once an admin has changed what the organization shows of them, it reads as not shown, whatever they have shown: else an admin could write one address after the other and read which of them the person has elsewhere. What is left is what an organization learns from its apps already: that somebody who joined with an address had shown it before. And an app is told the address that the organization has now once the person has shown it, also when an admin changed it: an admin who runs an app of their own there can still try addresses, one each time that the person opens it. The log, which others read too, does not say of such an address whether an app was told it, and says that in the same words in both cases (added 2026-12-27).
- **What has to find an organization first** (an app by the id it sends, a key by its hash) has a scope of its own for each purpose, and sees only the tables that purpose needs.
