# Agents, their keys, and what waits for a person

An agent is a program that runs part of an organization for you: a script, or an AI model with the `hallkeep` command. It can do almost everything a person can. What could hand over the keys waits until a person allows it.

## Give an agent a key

```sh
hallkeep key create deploy-agent --role admin             # everything but who is an owner
hallkeep key create wiki-agent --role admin --app wiki    # changes that app alone
hallkeep key create watcher --role auditor                # reads, and changes nothing
hallkeep key create report --role admin --read-only       # the same for this one key
```

The key is printed once. The agent gets it as `HALLKEEP_KEY`, and `HALLKEEP_SERVER` says where Hallkeep is. `hallkeep whoami` tells it who it is.

A key never does more than whoever made it may do at that moment. When they lose a role, their agents' keys do less from then on, and when they leave, those keys stop. A key that an agent makes goes back to the same person. `hallkeep key list` shows what each key does now, and `hallkeep key renew` makes another before one ends.

A key for named apps still reads all that its role reads.

## What waits

| An agent wants to | Because |
|---|---|
| make someone an owner or an admin, or invite them as one | they could do the rest themselves |
| take the role of an owner or an admin from someone | that is who can say no to it |
| make a key that changes something | it is another agent |
| be handed the link of an invitation | with it, it could join as that person |
| change the sign-in rules | everyone gets in by them |
| open an app to another organization, or turn it on again there | their people get in |
| accept an app from another organization | its owner learns who your people are |
| turn signing up on for an app, or let more people sign up to it | people from outside get in |
| make a customer of an app (a key that names the app does it at once where a person has turned that on) | somebody from outside is brought in |
| turn on that an app's own key makes its customers without asking | from then on nobody is asked |
| send people who open an app to a host that it did not have, once somebody was given the app | whoever has that place can act as them |
| change someone's address, or start a recovery for them | with the two together, somebody else gets in as them |
| give an app that more than ten people have another secret, another key for its proxy or only new addresses, or end its front check | nobody can sign in to it until it has been told |
| sign with another key for SAML, for every app at once or for one of them, once somebody was given such an app | it lets nobody in until it has the new certificate. To begin with a key while the apps that are there stay with theirs waits for nobody: nothing changes for them |
| change what people are called at an app that uses SAML, or what it is told of them, once somebody was given it | the app takes them for somebody else, or gives them other rights |
| let people in to an app that uses SAML also where it asks for a second step, for another way to sign in or for another kind of name than they have, once somebody was given it | the app asked for more than your own rules do, and no longer gets it |
| have an app do without PKCE, without signed requests where it uses SAML, outlast a sign-out, be told of a sign-out no more or somewhere else, or take headers that only Hallkeep should send; and have its proxy believed from more places, or end a front check that names them; once somebody was given it | less is asked of whoever comes to it |
| add an app under a SAML id that another app has or had, or give an app such an id | whoever has a name at the one is taken for the same person at the other |
| give somebody an id at an app that belonged to somebody else | they open what was theirs |
| take an app or a role in it from the people of another organization | their own admins have not asked for it |
| change where letters are sent from | that server reads the links in them |
| keep the audit log for a shorter time | what is older is gone for good |
| remove an app that knows somebody by an id of their own, that somebody came to by SAML, or where Hallkeep knows of an account of somebody's or told it their address | the ids, what was set up for SAML, and what is known of the accounts with any yes to them, are gone for good |
| take something from more than ten people | it is hard to undo |

The last one counts all agents of the organization together, over a day. Ten people one at a time are ten people. Whoever has again what was taken does not count.

An app that nobody was ever given can be set up without a yes, but for the two that are about an id: what stands behind one at the app was somebody's before. One that holds nothing of the kind can be removed again. A yes to removing an app is to what kinds of things go with it: if one person more has an id there by then, it still counts.

Nobody says yes to a recovery of their own, also when nobody else is there to: a yes says that you know them, and nobody can say that of themselves.

It is the same whether the agent uses the command, the API, a configuration file or [MCP](../mcp/README.md). A plan waits as a whole when one line of it does.

Everything else is done at once, and `hallkeep audit` names the agent and the person its key goes back to.

## What the agent sees

The command ends with exit code 9 and prints a link. Nothing was done yet, and nothing has to be sent again: once a person says yes, Hallkeep makes the change itself. `hallkeep approval show <id>` says what has become of it. Over the API the answer is `202` with the same link. A change waits for a day, then it is dropped.

**Invitations.** An agent invites people at once, also without a mail server. It is not handed the link then: the answer says that nobody has it yet. It asks for the link with `--hand-me-the-link`, which waits until a person allows it, and passes it on then. With a mail server the link goes out by itself.

A configuration file waits once. When the agent plans and applies the same file again, the new plan takes the place of the one that waits. Plans of an AI model are for once and wait beside each other, and the same one again asks nobody twice. A plan says beforehand that it will wait, or that it may.

A new key is printed right away, and works once a person has allowed it.

## What the person sees

The link opens a page that says in plain words who asks, for whom, and what would change. Nobody but a person can answer there, with a sign-in from the last 15 minutes. An agent cannot say yes, for itself or for another.

- Say yes only to what you expect. The agent may have read something that talked it into this. Names on the page were written by others, and stand in quotes. An agent may rename things, so the page also says where an app leads, how many people have it, and what it was called in the last 30 days. Of a person it says since when they belong here, who invited them, whether they have shown that the address is theirs, and whether somebody else with that name is here or has just left. Whoever gets a role is told by themselves, however many they are.
- When something has changed since the page was opened, nothing is done, and the page shows what would happen now.
- Whoever the agent works for may say yes too, when their role is high enough: they could make the change themselves. They can always say no, unless it is about them.
- Nobody answers what is about themselves, neither with a yes nor with a no: that they leave, a role that they get or lose, access that is taken from them or a group that they are taken out of, their address, a recovery for them. Where many lose something at once, as when an app is turned off, any of them may answer. Somebody else does. When there is nobody else who can, they do, as they could by hand. A recovery of their own is the one thing that they never say yes to. An admin can still end any agent, and what it asked for ends with it. When that was about themselves, the page says so to whoever opens it and leads to doing it by hand.
- When it can no longer be done, because somebody left or did it already, your yes says so, and it waits no longer.
- What another version of Hallkeep wrote down and this one cannot show can only be refused.

People who make one of these changes themselves need nobody's yes, but the same recent sign-in.

**When you update.** Copies of a version that does not know approval let an agent do everything at once. So it holds from the moment that the last old copy has stopped.

## End an agent

```sh
hallkeep agent list                 # what each can do now, until when, and who made it
hallkeep agent show deploy-agent    # its keys, and those that were made with them
hallkeep agent end deploy-agent     # ends all of them
```

A change that it is in the middle of is either finished before the answer comes or not made at all. What waits for it can no longer be allowed.

## Turn approval off

An admin can, signed in as themselves, and no agent can. There is no page for it yet: it is `agents_need_approval` in `PATCH /api/v1/organizations/{organization}` of [the API](../api/openapi.json), which takes the session of someone signed in and not a key.
