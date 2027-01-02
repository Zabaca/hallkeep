# Configuration files

An organization's setup in one file: sign-in rules, outside logins, roles, groups, apps, who can open them, front checks. You change the file, `hallkeep plan` says what that would do and to whom, and `hallkeep apply` does just that, or nothing.

```sh
hallkeep export hallkeep.toml     # what is there now, as a file
hallkeep check hallkeep.toml      # what is wrong with it, without a server
hallkeep plan hallkeep.toml       # what it would change; changes nothing, prints an id
hallkeep apply 0193e0a2-...       # does what that plan says
```

`plan` and `apply` need a server and a key, as every command does (`hallkeep whoami` says whether they are set). A key with the role auditor can plan. Applying takes the role admin, and what only an owner may do takes an owner.

## The file

It is TOML. `hallkeep check --example` prints [one with every setting](../../crates/config/src/example.toml) and what each is for, and this is a whole one for a small company:

```toml
[rules]
methods = ["passkey"]

[groups.office]
title = "Office"
members = ["ada@example.com", "bo@example.com"]

[groups.dev]
title = "Developers"
members = ["cy@example.com"]

[apps.grafana]
title = "Grafana"
redirect_addresses = ["https://grafana.example.com/login/generic_oauth"]
secret = { variable = "GRAFANA_SECRET" }
roles = { admin = "Admin", viewer = "Viewer" }
access = [{ to = "dev", role = "admin" }, { to = "office", role = "viewer" }]

# An app that knows nothing of sign-in: the proxy before it asks Hallkeep (docs/front-check).
[apps.status]
title = "Status page"
access = ["office", "dev"]

[apps.status.front_check]
host = "status.example.com"
proxy_key = { variable = "STATUS_PROXY_KEY" }
```

- **An app that Hallkeep knows** takes a template and what it asks for, and the template says the rest: `template = "grafana"` and `blanks = { app_url = "https://grafana.example.com" }` under `[apps.grafana]`. `hallkeep app templates` lists them, and `hallkeep app templates grafana` says what to put where in the app itself, which a file does not do. What the file says beside it counts before the template, and a plan shows the app as it will be. **A template counts when the app is made and never after.** For an app that is there, `template` and `blanks` change nothing and the plan says so: the file manages what it says itself. So write into the file what is to be kept, or take `hallkeep export`, which writes the app out in full.
- **An app that uses SAML** has a table for that, and nothing of OpenID Connect and no front check beside it:

  ```toml
  [apps.wiki]
  title = "Wiki"
  access = ["office"]

  [apps.wiki.saml]
  id = "https://wiki.example.com/metadata"
  addresses = [{ address = "https://wiki.example.com/acs" }]
  ```

  A new one needs these two, which the app's settings page or its metadata has (`hallkeep saml read` shows them). In one that is there, what the table does not say stays. An app never goes from OpenID Connect to SAML or back: add it under another name. Certificates are whole, in PEM, and are no secret; a private key in the file is refused before anything is sent. What the app has to be told of Hallkeep is in `hallkeep app show wiki` once the plan was applied.

  An app that Hallkeep has a template for needs no table: `template = "slack"` and `blanks = { workspace = "northwind-dental" }` say the same, and as above they count only when the app is made. What a table says beside them counts before the template, setting by setting, so that `[apps.slack.saml]` with `another_account = true` and nothing else is enough. `hallkeep app templates slack` says what has to be so in the app first and what to put where.

  When another app has the same id, the two count as one: whoever has a name at one of them is the same person at the other. If they are two accounts at the service, say `another_account = true`. It is a word about that moment, so it counts only in a plan that makes the app or changes its id or an address. Of two that the plan makes, either can say it. Two apps with one id or one address are one place, and a name that two people have in one place takes a role that reaches both, for whoever applies the plan too. An export has it in a comment at the one that said it, and says at the other that it was said. The plan says for which apps this matters, and how many people would wait or be called something else.
- **How Hallkeep looks after the accounts in an app** is a table of the app, and only for one that is connected:

  ```toml
  [apps.wiki.provisioning]
  closing = "deactivate"
  puts_right = true
  ```

  A file connects no app and moves none to another address: either takes the token of the app, which Hallkeep has to use and tries at once, so no file and no plan has it. So where the app is new, it goes in this order: plan and apply the file without that table, connect the app with its address and token, and plan and apply the file with the table. Before that the whole plan is refused (`app_not_provisioned`), as it is with an `address` in the table that is not the one of the connection. The other settings say how this app does what the standard leaves open; `hallkeep check --example` has them all. An app without the table is looked after as before, also with `--allow-remove`. What an agent changes there waits for a person where the same change by itself does: to delete accounts and not turn them off, to put right at night what differs, and what becomes of the ids that Hallkeep gives.
- **Who can sign up to an app by themselves** is `[apps.wiki.sign_up]`: `open`, `domains` (only addresses at these; an empty list takes every address) and `waits` (nobody opens the app before somebody says yes). The first time it is turned on by hand, since somebody has to own the organization that is made for them, and until then a file with `open = true` is refused as `sign_up_by_hand`. So write `open = false` with the other two and apply the file, turn it on once with `hallkeep app sign-up wiki --owner ops@example.com` or in the console, and then write `open = true`. In the other order the app can be open to every address for a while. A file can turn it off, and on again into the same organization. With `own = true` each makes an organization of their own instead ([what the app has to do for it](../apps/README.md#customers-who-sign-up-by-themselves)). Then nothing has to be done by hand first, and nobody waits. It takes `keeps_apart = true`, your word that the app keeps its customers apart by `organization`, and without it the file is refused as `has_to_keep_apart`. The word is needed each time that this is turned on, and as long as it stands in the file it is given again. The plan names the roles that whoever signs up can give themselves (`each_makes_their_own`), and later those that it adds or calls something else (`role_for_the_taking`). An agent's plan that lets more people in waits for a person's yes, whatever else agents may do.
- **A login of another server** (Google, GitHub, any that speaks OpenID Connect or SAML) is a table by its title:

  ```toml
  [outside_logins."Google"]
  kind = "google"
  client_id = "123.apps.googleusercontent.com"
  only_domain = "example.com"
  lets_in = "here_or_invited"
  ```

  - **Its secret never stands in a file, and in no variable that a file names.** Whoever has the file could take it out again, and Hallkeep has to keep it whole. A file with one is refused before anything is sent, without showing it again. Give it once: `hallkeep outside-login set ID --secret-file FILE`.
  - **No file turns one on.** Apply the file, give the secret, have somebody try it, and then an owner turns it on, in the console or with `hallkeep outside-login turn-on ID`. `enabled = true` for one that is off is refused with that page (`outside_login_by_owner`). For one that is on it changes nothing, so an export can be put in again. Without the line it stays as it is.
  - **`enabled = false` turns one off at once**, and whoever has no other way in is out. An agent's plan waits for a person's yes, whatever else agents may do. When it was the last one, `outside_login` leaves the ways to sign in, and the plan says so. A file whose `[rules]` have `outside_login` in `methods` after that is refused, and so is one without it, or with a second step, while a login is on. One plan that both adds another way to `methods`, such as `password`, and turns that last login off is refused as `no_owner_left` when no owner would get in without the new way, although one would with it. Do it in two: first apply the file with the new way added, `outside_login` still there and the login as it is. Then turn the login off and take `outside_login` out of `methods`, and apply again.
  - **No file has everybody come through one.** `methods = ["outside_login"]` alone is an owner's to set, signed in, with the owners who come in with a passkey as well. A file that begins to say so is refused (`only_outside_by_owner`), and one that says so where it is the rule changes nothing. Turning that login off by a file brings the usual ways back.
  - **An app's customers.** A file does not say that a login is open to them, and does not remove one that is (`outside_login_is_open`), unless the app goes with it.
  - **One that is on is not changed**, but for its title, and by SAML the names of its attributes: it counts as tried only as it is. The same file can turn it off and change it. Then it is tried again, and an owner turns it on.
  - **`kind` and `issuer` never change.** For another server, add another login. The certificates of one by SAML are whole, in PEM, and are no secret. While it is on, or somebody is connected to it, neither they nor the address of its sign-in page change by a file, nor by one that turns it off as well (`outside_login_by_owner`): whoever has the key to a certificate can come in as anybody who is connected. An owner changes them, on the login's page in the console or with `hallkeep outside-login add-certificate`. A file that says what the login has now fits.
  - Another title is `renamed_from`, with the title or the id that it has now. When somebody gave it another one by hand, the file is refused (`outside_login_renamed`) until it says the new title, or `renamed_from`: nothing is added or removed. So is one that left a login out and adds another of its kind: name both, and both stay. Of two with one title, each is named by its id, and an export does that.
- **What the file does not say stays as it is.** A group without `members` keeps those it has. A list that is there is the whole list.
- **People are named and not added.** They are in the organization already, and a file names them by their address. Where two people have one address, use the id from `hallkeep person list`. When an admin changes somebody's address, change it in the files too: the next plan refuses the old one as `person_not_found`. A domain in another alphabet can be written as people type it, and an exported file has it in its plain form (`xn--`).
- **A new owner is named by their id**, not by their address (`owner_by_address`). An admin can change with which address somebody is shown, and may not make an owner. `hallkeep person show` says who changed the name or the address of somebody last. For whoever is an owner already the address will do, since only an owner changes that one. An admin can still give the same address to somebody else, and then the file is refused (`several_people`) until it has the id.
- **Whoever left and came back is made an owner by hand**, once, with `hallkeep person give-role` (`owner_came_back`). Coming back brings nothing back of what they had, and an admin alone can invite them. After that the file fits again.
- **There is no word for everyone.** Access is given to groups and people. For everyone, make a group with all of them, such as `[groups.everyone]`, and add whoever joins.
- **A new name for something** is `renamed_from = "its old name"`. Without it, a new name is a new thing, and the old one stays without its file.

For an editor that knows JSON Schema, put this first in the file: `#:schema https://raw.githubusercontent.com/Zabaca/hallkeep/main/docs/configuration-files/schema.json`. `hallkeep check --schema` prints the one of your version.

## Removing

Taking something out of the file removes nothing by itself. Every plan of the file lists it under "Not done without --allow-remove" for as long as it is there, whether or not you applied one in between. To remove it, plan with `--allow-remove`, now or in a month: that removes what this file set before and does not name now, and whatever is in one of its lists there and not here. It never removes something that no file set. An outside login that goes is turned off by the same plan if it is on, nobody who was connected to it is any more, and an agent's plan waits for a yes. A group that goes is also taken out of the invitations that are still open, and the plan does not say so: `hallkeep invitation list --state open` shows them. Whoever moves or removes many people at once needs several plans: one takes away at most 1000 grants and places in groups (see "What a plan is worth").

To keep it without the file, plan with `--let-go` and apply that: it stays as it is, and no file sets it from then on. The rules, the roles inside Hallkeep, the organization and the access to an app of another organization cannot be removed, so leaving them out always lets go of them.

A shorter `audit_kept_days` also needs `--allow-remove`, since the entries that are older go for good.

## Secrets

A file says where a secret is and never what it is. `hallkeep plan` reads it on the machine where it runs, from a variable or from a file whose path begins in the folder of the configuration file, and Hallkeep keeps only its hash.

```sh
hallkeep new-secret app        # what an app shows: its client secret
hallkeep new-secret proxy      # what the proxy before an app shows
```

Give the same secret to the app. A new one also needs its client id and the issuer, which nobody knows before: the answer to `hallkeep apply` has both, and once the app has them too, people can sign in to it. Without a `secret` line a new app gets one that nobody knows; `hallkeep app new-secret NAME` then makes one and shows it. When the secret in the variable is another than before, the plan says that it changes, and the one before stops working when you apply it.

## What a plan is worth

- It can be applied for an hour, once, by anyone in the organization who may make each of its changes alone. It is of no use to whoever may not.
- It is refused as `plan_outdated` when anything that it rests on was changed since, also by another plan. Plan again and read what is different.
- All of it is done or nothing. If the answer to `apply` is lost, send it again: it says `plan_applied` if it was done.
- Whether a host or an owner's way to sign in fits is known only when it is applied, but for an outside login that is turned off: when no owner would get in without it, the plan is refused as `no_owner_left`, unless whoever plans may only read or the file makes somebody an owner. It is refused then with the reason, and nothing is done.
- Whoever ends a key, takes access or removes someone meanwhile goes first. A plan that is in the way of that makes room and answers `database_busy`: apply it again. Every other change in the organization waits until it is done. One that takes longer than 8 seconds is refused as `plan_too_long`. Apply it once more, since the database may only have been slow. If that is refused too, apply a part of the file first, without `--allow-remove`, and then the whole file under the same name. When it only takes away, leave a part of that in the file, plan and apply it, and take out the rest after that. Of a large group, take out its people first, in parts, and the group last. (200 new apps and 5000 people in 200 groups took about 2.5 seconds, and about 3 with a database that answers 4 milliseconds later. 1000 people who left a group of 5000 with 40 apps, all of which they had opened, took about 2.5 seconds.)
- An app of yours can be open to other organizations. The plan says which of them lose it, can open it again because the file turns it on, or sign in to it in another way. It does not say how many people that is, since that is theirs to know.
- Whoever loses an app by it is signed out of that app when it is applied, and the app is told if it has a `tell_sign_out_address`. Whoever still has the app in another way at the end stays signed in.
- One plan takes away at most 1000 grants, places in groups, groups and roles in apps, taken together. A whole group counts once, however many are in it, and an app that goes does not count. More is refused as `plan_too_large`: leave a part of them in the file, plan and apply it, and take out the rest after that.
- An app has at most 1000 roles, whichever way they are added.
- A file is at most 1 MiB. The export of a large organization can be longer: one with 40,000 people in 400 groups has 7 MB. It then says so in its first lines. Split it into several files, each with groups, apps or `[people]` of its own ([more than one file](#more-than-one-file)). The list of a single group passes 1 MiB at some 34,000 people: leave out its `members`, and whoever is in it stays. To put so many into a new group, use the API.
- A file has at most 70,000 tables and 400,000 words, signs and line ends in it. Each `[...]` that begins a line, each `{` and each dot in a name counts as a table. A file of 1 MiB with nothing but small groups, the most that a real one holds, has 35,000 and 281,000. One with more is refused as `file_too_long`, with the place where it is too much, by `hallkeep check` too: split it in the same way.
- A few files are worked on at a time, one for each caller and each organization. The others wait up to 5 seconds and are then told `plans_busy`: try again.

Each change has its own entry in the audit log, by whoever applied it and with the plan's id.

## More than one file

Each group, each app with its access, each front check, each outside login, each role inside Hallkeep, the rules and the organization itself is set by one file at most. So one file can have the groups and another an app, and the second can give access to the groups of the first. A second file that sets the same thing is refused, and the message names the first. When a file is called something else now, plan it once with `--takes-over OLD-NAME`. Files are known by their names without the folder; `--name` gives another.

To move something from one file to another, take it out of the first, plan that with `--let-go` and apply it, and then plan the second. Every file can begin with `[organization]` and its `name`, so that it is never applied to another organization. The name alone sets nothing.

Whoever changes something by hand that a file sets is told so. The file's next plan changes back what the file says otherwise. A name is not changed back: a group, an app or a role of an app that was renamed by hand is a new one to the file until that says the new name, or `renamed_from`, and the one there is listed as more than the file says. What was added by hand to a list in the file, such as someone in a group, is listed and stays, until a plan with `--allow-remove` takes it away. The same goes for whoever joins by an invitation that gives a group or a role: name them in the file once they are here. So a plan of an unchanged file, once a day, shows what was changed beside it. When somebody leaves, Hallkeep says which files name them, by the plan of each that was applied last. So a plan that changes nothing and names other people than that one can be applied too, and `hallkeep plan` says so. `hallkeep app show` and `hallkeep group show` say which file sets one.

**A change for once.** What is written like a file and is none can be sent to the API with `"once": true` in the place of the name, and [an AI model](../mcp/README.md) does that. No file sets anything because of it, so a later change by hand stays. What a file sets it cannot change, since the next plan of that file would change it back: it is refused, with the name of the file.

## In a pipeline

On a proposed change, `hallkeep check` and then `hallkeep plan` with an auditor's key, and show what it prints. Once it is agreed to, plan again and apply that:

```sh
set -e
hallkeep plan hallkeep.toml --json >plan.json
jq --raw-output '.changes[].says, .effects[].says, (.left[] | "Not done: " + .says),
  (.notes[] | "Note: " + .detail)' plan.json
hallkeep apply "$(jq --raw-output .id plan.json)"
```

With `--json`, `empty` says whether the organization is as the file says already (a shorter log that is not allowed yet makes it false, though nothing changes), `takes_away` whether someone loses something or something that an app could do before stops, `needs_role` who can apply it, and `effects` who can open what from then on. `left` is what the file has otherwise and what stays all the same, and `notes` is what comes with the changes and does not show in them, such as that apps are told the new name of a group. The answer to `apply` has `new_apps`: each app that it added, with the `client_id` and the `issuer` that its own settings ask for next. For one that uses SAML a note says where that is (`saml_app_to_be_told`). An error has a `code` that never changes, `done` when something was done all the same, and in `faults` each thing that is wrong with its `line`, its `column` and what to write there. The exit codes are in `hallkeep --help`.

## What is not in a file

People and their invitations, keys and agents, and what one organization offers to another. They are given once, end by themselves or need someone else's answer, so there is no state to keep in a file. No plan puts anybody out of the organization: `hallkeep person end` does.

The pictures of the sign-in pages are not in one: they are set with `hallkeep look picture`, and applying a file leaves them. The rest of a look is, in `[organization.look]` and `[apps.NAME.look]`. A title or a line that is there already is taken as it is, also where a newer Hallkeep would refuse it as a new one; `hallkeep check`, which asks no server, names those.

Who owns the organization that is made for those who sign up to an app is not in one. Where each makes their own, an export has `own = true` without `keeps_apart`: it changes nothing there, and whoever applies it elsewhere says that themselves.

Of an outside login, the secret is not in one, nor that somebody tried it, nor who is connected to it, nor to the customers of which app it is open. Which owners need not come through it is not in one either. An export says which are on, and says in a comment where a secret is needed.

An organization's own mail server is not in one either. Only a letter shows whether a server, its login and its password work together, so they are set with `hallkeep mail change` and tried with `hallkeep mail test`. No plan changes or removes them.

The tokens with which Hallkeep looks after accounts in apps are not in one, and neither is any yes to what is done with an account: to a preview, to whoever waits, or to whose the workspace at the app is. Each is said once, by somebody who has looked.

For apps that use SAML, the organization's key is not in one, and neither are the ids that people have at an app from before. A plan that adds such an app makes the key if there is none. The ids are given with `hallkeep saml give-id`, and an app that has some keeps its id.

An exported file says all this in its first lines, and whether there is such a mail server. To set up the same organization elsewhere, invite its people first, set the mail server, and give its owners by the ids that they have there.
