# An app of your own

You build an app in TypeScript, and people are to sign in to it with Hallkeep. This page says what is yours to decide, what the app has to do, and in which order. [`@hallkeep/js`](../../packages/js/README.md) does the protocol, and its README is the reference. [examples/app](../../examples/app/README.md) is a whole app that does all of this, up with one command.

**If an agent does the work,** give it [the page for agents](agents.md), an address of a Hallkeep to try on, and a key. It has all that is needed to do the work. What you decide below, it will ask you.

All that the links here lead to is at https://github.com/Zabaca/hallkeep.

## What you decide

| | |
|---|---|
| **Who uses the app** | Your own colleagues only: one organization, yours. Or several customers: each is an organization with its own people, and Ana Duarte can be at two of them |
| **Which roles it has** | A role is the app's own, such as `editor`. Say for each what somebody can do who has it, and what somebody can do who has the app and no role. Fewer are better: one is often enough |
| **What cannot be undone** | Deleting, paying, sending. There the app asks Hallkeep at that moment whether the person still has the role |
| **Whose is what is there already** | Data from before belongs to nobody. Say which organization gets it, by the id that the real Hallkeep has for it: a Hallkeep to try on has another one. Where the data is of several customers already, say it for each |

Groups are not for this. An organization makes its own, and one of a customer's can be called anything. A customer gives a group of theirs a role in your app, and the app sees the role.

## What the app does

1. **It hands the addresses under `/auth` to the library,** before anything else looks at a request.
2. **It asks who is there at every address,** and at which organization: `session(request, { organization })`. For your own colleagues that is your organization's id, always. For customers it stands in the address of the page, such as `/o/<id>/tasks`.
3. **It keeps everything by the organization's id** and looks for it by that. Nobody's `sub` is enough: it is the same at every organization that they are at.
4. **It looks at the role where something is done,** and not only where the button is drawn.
5. **It takes a form only from its own pages.**
6. **It lets no page behind signing in be seen again without asking.** `cache-control: no-store` empties the button Back once somebody signed out in the app. When they signed out in Hallkeep, or lost the app, it does not in Chromium, so a page also asks who is there when it is shown again. [The README has the lines](../../packages/js/README.md#a-page-that-is-seen-again), and with React the library does it.

What goes wrong without the second and the third is quiet: somebody reads or changes the data of another customer, and nothing says so. So try the app with two organizations before you give it to anybody, also when you have one customer.

## What it cannot count on

- **A role that was taken away works for up to five minutes more,** while somebody still has the app. Taking the whole app away counts at once, since Hallkeep tells the app. Before what cannot be undone the app calls `refresh`, which asks now.
- **What an organization calls itself is typed by somebody there.** Show it as text. It can change, and two can have the same, so find nothing by it and know nobody by it.
- **An email address is not who somebody is.** It is there only when Hallkeep knows that it is theirs, it can change, and it can be another one at another organization.
- **A browser has one sign-in.** Whoever goes over to another customer in one tab has done so in all of them. The library notices when you ask for the organization, and has the page with the way back.

## Another customer

```sh
hallkeep app customers add notes --title "Lakeside Bakery" --owner june@example.com
```

This makes the organization, opens your app to it, and sends June a letter with the link by which she owns it. She has the app once she has joined, and so has whoever she invites to it: from her pages, or by naming your app on the invitation (`hallkeep person invite ... --app notes` there). You change nothing there, and she nothing at yours. Her own pages for that are at `/console/<the organization's id>` on your Hallkeep, with its people, how they sign in, and the organization itself: a link that your app can put in its settings. `hallkeep app customers list notes` says which there are.

- **An agent's key waits for a person,** with exit code 9 and a link. That is as it should be: whoever says yes brings in somebody from outside. With `hallkeep app customers on notes`, which takes a person's yes, a key that names the app makes the customer at once, and a letter goes to a real person.
- **It takes a mail server** (`HALLKEEP_MAIL_HOST`). Without one an agent is refused with `no_mail_server`, since it would be handed the link of an owner.

June says who else of hers has the app, and as what, in her console: Apps, "From other organizations". The command for it is `hallkeep access grant --app <the app's id> --group staff --role editor`, with the id from `hallkeep app from-others`.

An organization that is there already takes your app by an offer. You run `hallkeep offer make notes --to <its id>`, which `hallkeep organization show` says to somebody there, and they run `hallkeep offer accept <the offer's id>`. At both of these an agent's key waits for a person.

## Customers who sign up by themselves

```sh
hallkeep app sign-up notes --own --keeps-apart
```

From then on whoever is new types their address and the digits of a letter, says what their organization is called, and owns it. Your app is open to it at once. It is a customer like the one above, and stands in the same list. In your app, lead to `hallkeep.signUpPath()`, as [the example](../../examples/app/README.md) does. They have the app without a role, and give themselves one in their console.

**`--keeps-apart` is your word that the app keeps its customers apart by the claim `organization`,** which is the second and the third of [what the app does](#what-the-app-does). Hallkeep cannot see whether that is so, and refuses without the word. If it is not, whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had: they sign up again and make one of their own. The word is asked for again each time that this is turned on. The console asks for it under "Signing up" on the app's page, and a [configuration file](../configuration-files/README.md) says `keeps_apart = true` beside `own = true`.

**Whoever signs up owns their organization, and can give themselves every role that the app has.** So no role may open anything of another customer, or of yours. Your own people are those of your organization's id. An app with roles for its own staff looks at the organization as well as at the role. `hallkeep app-role list notes` says which roles there are. The refusal and the page of a yes name them, and Hallkeep says so again when you add one.

- **Whoever a colleague invited opens the link in that letter.** Only an invitation by your app's key, or to a customer's first owner, is offered to somebody who signs up instead.
- **Sign up from your first page,** with no organization named. Where your app names one that is there already, nobody makes another: Hallkeep says that somebody there can invite them.
- **What they call it is theirs to choose,** and two can have the same name. Nobody has looked at it.
- **One person makes ten at most** for one app. One that has ended counts for 30 days more.
- **Nobody waits for a yes,** so it does not go together with `--wait`. `--only northwind.example` holds here too.
- **An organization that somebody made by signing up** has nobody make customers of their own by an app of its own.
- **An agent waits for a person,** who reads that word too before they say yes.

`hallkeep app sign-up notes --off` ends it for whoever comes next, and those who are there stay.

## Before it is for real

- **The data from before, moved once,** to the id that `hallkeep organization show` says at the real Hallkeep. Where it is of several customers already, each of them is an organization there first, and its data goes to its own id. Each Hallkeep has ids of its own, so what was moved to that of one to try on belongs to nobody in the real one, and nobody sees it. Try the move on a copy, throw the copy away, and never go on with a database that was filled in a trial.
- **An app of its own in Hallkeep for each place that it runs,** such as `notes` and `notes-dev`. Then no secret of your machine opens the real one, and each is told of its own sign-outs.
- **`https`,** and the addresses of the real place given when the app is added. Once people have access, an agent that adds another address waits for a person to say yes.
- **A store that every copy of the app shares.** The one in the memory of a process is for trying: a restart signs everybody out.
- **Its secrets out of the repository.** Where one got out, `hallkeep app new-secret <app>` makes another, and the one before stops at once.
- **Hallkeep can reach it.** An app in a private network is told of a sign-out only when `HALLKEEP_OUTGOING_NETWORKS` names that network.

## When it does not work

| You see | It is |
|---|---|
| A page of Hallkeep that says no, with a reference | `hallkeep explain <reference>` says why and what mends it |
| "You do not have access" | Nobody has an app by themselves, not even an owner: `hallkeep access grant` |
| "Signing in is not set up right in this app" | The app's log says which setting, and what it has to be |
| Signed in, and at the next page not | The browser dropped the cookie (Safari on `http://localhost`), or each copy of the app has a store of its own |
| Signed out in Hallkeep, and still in the app | `hallkeep audit` says when an app could not be told, and why |
| A role is an error | It is not in `roles` of `createHallkeep`, or is written in another way than `hallkeep app-role list <app>` says |

`hallkeep app show <app>` says when somebody last got in, and what stopped the last one who did not.

## Without the library

An app in another language signs people in with any library for OpenID Connect that is certified. What to give it is what `hallkeep app add` prints. It then has to do by itself what is said above, and:

- **Name the organization** in the parameter `organization` of the request to sign in, by its id. Anything else in there is refused as `invalid_request`.
- **Hold the claim `organization`** of the ID token against the one that was asked for. It has the `id`, the short `name` and the `title`. Ask for the scope `roles` to be told the roles.
- **Take the refresh token once.** Each one is used up by the answer that it gets, and one that comes back later ends the sign-in.
- **An API** checks the signature, `iss`, `aud` and `typ` (`at+jwt`) of an access token, and takes the organization from the claim `organization` in it.
