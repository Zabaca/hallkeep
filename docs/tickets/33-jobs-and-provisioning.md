# 33. Provisioning: apps that make and close their own accounts

**Outcome:** giving someone access makes their account in the app, and taking it away closes it, without anyone's existing account being touched by surprise.

**Read:** RFC 7643 and 7644; `docs/research/proving-it.md` section 3; 11's jobs.

**Owns:** `crates/scim`, its modules in `store`, `api` and `console`.

## Build

- **Look up, preview, then act.** The first connection reads what the app has and shows: matched by address, to be made, there but not known here. Nothing is sent before a person or an approved agent says yes. What is not known here is never changed or closed, only listed.
- **After that** each change of access, name, address or group is a job; one person's jobs run in order; tried again with growing delays and as long as the app says to wait; after a day it is given up, shown on Home, and can be run again.
- **Closing** is `active: false`. Nothing is ever deleted unless the app's settings say so, by name and with a warning.
- **How apps differ is data,** not branches in the code: `externalId` needed, PUT erases what is left out, no groups, one filter for each request, no deletion.
- **Every night** the app's list is compared with ours and differences are shown; they are not put right by themselves unless that is switched on.
- The token is sealed, tested before it is saved, and never shown again.

## Done when

The same set of cases runs against a strict server written by others and against stand-ins that behave as Slack, GitHub and an app that breaks half way. A program stopped at any point of a job leaves no second account (tested by stopping it at each). A preview that is out of date is refused.
