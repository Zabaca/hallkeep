# An app of your own

You build an app in TypeScript, and people are to sign in to it with Hallkeep. This page says what is yours to decide, what the app has to do, and in which order. [`@hallkeep/js`](../../packages/js/README.md) does the protocol, and its README is the reference. [examples/app](../../examples/app/README.md) is a whole app that does all of this, up with one command.

**If an agent does the work,** give it [the page for agents](agents.md), an address of a Hallkeep to try on, and a key. It needs nothing of this page. What you decide below, it will ask you.

All that the links here lead to is at https://github.com/Zabaca/hallkeep.

## What you decide

| | |
|---|---|
| **Who uses the app** | Your own colleagues only: one organization, yours. Or several customers: each is an organization with its own people, and Ana Duarte can be at two of them |
| **Which roles it has** | A role is the app's own, such as `editor`. Say for each what somebody can do who has it, and what somebody can do who has the app and no role. Fewer are better: one is often enough |
| **What cannot be undone** | Deleting, paying, sending. There the app asks Hallkeep at that moment whether the person still has the role |
| **Whose is what is there already** | Data from before belongs to nobody. Say which organization gets it |

Groups are not for this. An organization makes its own, and one of a customer's can be called anything. A customer gives a group of theirs a role in your app, and the app sees the role.

## What the app does

1. **It hands the addresses under `/auth` to the library,** before anything else looks at a request.
2. **It asks who is there at every address,** and at which organization: `session(request, { organization })`. For your own colleagues that is your organization's id, always. For customers it stands in the address of the page, such as `/o/<id>/tasks`.
3. **It keeps everything by the organization's id** and looks for it by that. Nobody's `sub` is enough: it is the same at every organization that they are at.
4. **It looks at the role where something is done,** and not only where the button is drawn.
5. **It takes a form only from its own pages.**

What goes wrong without the second and the third is quiet: somebody reads or changes the data of another customer, and nothing says so. So try the app with two organizations before you give it to anybody, also when you have one customer.

## What it cannot count on

- **A role that was taken away works for up to five minutes more.** Hallkeep tells an app at once when somebody loses it altogether or signs out, and not when their role changes. `refresh` asks now.
- **What an organization calls itself is typed by somebody there.** Show it as text. It can change, and two can have the same, so find nothing by it and know nobody by it.
- **An email address is not who somebody is.** It is there only when Hallkeep knows that it is theirs, it can change, and it can be another one at another organization.
- **A browser has one sign-in.** Whoever goes over to another customer in one tab has done so in all of them. The library notices when you ask for the organization, and has the page with the way back.

## Another customer

For now a customer is made at the machine that Hallkeep runs on, and takes your app by saying yes to an offer:

```sh
hallkeep organization create "Lakeside Bakery" --owner june@example.com   # at the machine; prints a link for June
hallkeep offer make notes --to <the id of Lakeside Bakery>                # you
hallkeep offer accept <the id of the offer>                               # June
hallkeep access grant --app <the id of the app> --group staff             # June, as for each group and role
```

The id is what `hallkeep organization show` says to June. She sees your app with `hallkeep app from-others`, and not in her console yet.

## Before it is for real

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
