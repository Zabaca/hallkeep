# Moving in from authentik

Hallkeep stands beside your authentik under a host name of its own, and the apps move over one by one. Until the last one has moved, nothing in authentik is changed, so each step can be taken back.

**Not all of it is there yet.** It looks, brings people with their passwords, writes groups and apps as files, keeps the ids by which the apps know people, and says where the two differ. **The connections of apps with SAML do not come,** nor what such an app calls each person. Add them by hand, with `hallkeep saml add`.

It reads authentik 2026.11, and 2026.8 from 2026.8.7 on.

**Words:** people are *brought*, which the owner's page calls copied. An app is *switched* when it asks Hallkeep and no longer authentik. An app's *id* for somebody is the name or number by which it finds their things. A *flow* is a row of pages in authentik that people go through to sign in or to open an app.

**Hallkeep has to be there first,** under its own `https` address, for good, with your organization in it: [Try it](../../README.md#try-it) in the main guide sets it up. Only step 2 needs none.

## 1. Make a token

It has to be a superuser's. authentik shows others less and does not say so, and an app whose access is left out looks open to everybody.

In authentik's admin interface, under Directory, Tokens and App passwords, make one with the intent **API Token**, for yourself, that **ends tomorrow**: the form has 30 minutes in it. Whoever has it can do everything there. So give it to the command in a variable, where no history of the shell keeps it:

```sh
read -rs AUTHENTIK_TOKEN && export AUTHENTIK_TOKEN
```

## 2. Look

```sh
hallkeep import authentik look https://authentik.example.com
```

It needs no Hallkeep, and changes nothing anywhere. With 200 people it takes a minute or two, and says nothing until it is done. With `--json` you get the same for a program, with everybody named.

Read it from the top:

| It says | Do this |
|---|---|
| **Settle this in authentik first** | Mend it there and look again. Two people with one address are in no file, and groups that would have one name stop all files |
| **The table of apps** | Compare the two numbers of each. `nobody` means that its access rests on something Hallkeep cannot judge, such as a policy written as code. The reason stands further down |
| **Moving an app changes three settings** | Nothing yet. For an app that has the name of one of [our templates](../../templates/README.md), it says what the three are called there. Step 8 is where you change them |
| **Flows that can turn people away** | Look at each one in authentik. If everybody the apps are given to may pass, look again with `--let-past` and its name. If not, leave it: the apps stay for nobody until you say whom they are for |
| **How people will sign in here** | How many have to get a letter, at least. If people can change their own address there, turn that off (System, Settings) |
| **What does not come, or comes and needs a look** | Each has a line that says what to do |

An app is told the groups of a person by their short names. If one gives rights by a group's name, as many do for their admins, note what stands beside "It has another name here": step 8 needs it.

**If you invite your people by hand,** and bring nobody, write the files now, and go on with step 5. Otherwise step 4 writes them.

```sh
hallkeep import authentik look https://authentik.example.com --into from-authentik --organization northwind
```

Give the same `--let-past` as before. `northwind` is the short name of your organization in Hallkeep. The folder must not be there yet, and only you can open it: `groups.toml`, and a file such as `app-wiki.toml` for each app. They name people, and hold no secret.

## 3. Ask an owner

This comes before you invite anybody. It reads authentik, brings nobody, and prints two things: a link for an owner of your organization, and the command that brings the people once the owner has said yes. It also names the service accounts there, which are programs and do not come.

1. **Name a mail server of Hallkeep's own:** `HALLKEEP_MAIL_HOST` and the settings beside it. Without one nobody gets a letter, and whoever comes with a password alone cannot set up the second step that the usual rules ask for.
2. **Make a login for the database that authentik runs on, never for a copy or a backup.** Passwords and the digits of apps come from there. Run [login-2026.11.sql](login-2026.11.sql) or [login-2026.8.sql](login-2026.8.sql) there with `psql`, as authentik's own login, and set a password with `\password hallkeep_import`.
   - **It ends at the next midnight of that server.** The yes lasts for 24 hours, so if it comes on the next day, run [login-remove.sql](login-remove.sql) and make the login again.
   - If `\dn+ public` shows a line that begins with `=UC/`, this login can do more than read, and the page says so. It works all the same: give its password to nobody, and remove the login on the same day.
3. **Put its password into `AUTHENTIK_DATABASE_PASSWORD`,** as you did with the token. Never put it into the address, where the shell's history keeps it.
4. **Run this at Hallkeep's own machine,** with the settings that Hallkeep runs with, the token of step 1 in `AUTHENTIK_TOKEN`, and the same `--let-past` as before:

```sh
hallkeep import authentik people https://authentik.example.com --authentik-database postgres://hallkeep_import@127.0.0.1:5432/authentik
```

Without `--authentik-database` it works too, and then everybody needs a letter to get in. `--unused-days` is how long a password from there is good if nobody uses it here: 90 unless you say otherwise.

The page has a part for the owner: whose addresses to look at, who comes and who does not, how each gets in the first time, and what they find in their apps. **Only somebody who knows the people can read that part:** an address that somebody wrote for themselves there may be another person's. The part under it, "For whoever runs the move", is yours, and is only there when something is wrong. Read it before the owner says yes, put right what it names, and run the command again: that makes a new page. The yes lasts for a day.

**Is one of them a member here already,** such as the owner? They come once it is shown here that their address is theirs. They sign in and say so, which takes a letter. If they typed it here themselves and you know that it is theirs, `hallkeep vouch ADDRESS --yes` at Hallkeep's own machine does as well. **Where an admin wrote it, only they can say so.** Until then the page has them among those who stay.

**Turn off early that people write their own details there,** and do not wait for the page to say so. Whatever somebody wrote before stays written: where an app knows people by it, they start from nothing in that app, and whoever was added before authentik's log begins is shown to the owner with the id, because nobody can look it up.

**Was there an app here before you began?** If it has the short name of another one in authentik, the two are taken for one app. The page and the command ask whether they are, where nothing shows it: [two apps with one short name](#two-apps-with-one-short-name).

**You answer for the ids that the page speaks of,** not the owner. They are what authentik tells each app of each person. No app was asked whether it knows them by that.

## 4. Bring them

Within the day, with the same settings, and with the key ring that Hallkeep runs with (`HALLKEEP_KEY_RING_FILE` or `HALLKEEP_KEY_RING`). It holds the keys with which Hallkeep encrypts its secrets, here those of apps with digits:

```sh
hallkeep import authentik people https://authentik.example.com --authentik-database postgres://hallkeep_import@127.0.0.1:5432/authentik --move 019b5e0c-6b1f-7c52-8a43-0d6f1c2b7e90 --into from-authentik
```

It reads authentik once more and holds each person against what the owner read. It sends nobody a letter.

| Since the owner looked | What happens |
|---|---|
| Nothing is another | They come, with the password and the digits that they have there |
| Their password, or what is asked for beside it, such as the app that shows their digits | They come without either, and are named. An admin has a link sent to them: [who has not come yet](#who-has-not-come-yet) |
| Their name, their address, what they sign in as, or an id of theirs | They do not come, and are named. If the change is right, ask an owner anew |
| They were disabled or locked, or can write their own address now | They do not come, and are named. Mend it there and give the same command again |
| They were added | They do not come, are in no file, and are named. The next page has them |

**From now on there are two passwords.** Whoever changes theirs in authentik still has the old one here, and so has anybody else who knows it. Shortly before the first app, make a new page and bring them again: that brings the new ones for everybody who has not signed in here yet. Whoever has changes it here.

**From now on end whoever leaves in both, at once,** until authentik is off: `hallkeep person end ADDRESS` here, and disable them there. Whoever is disabled only there still gets in here.

**Recovery codes of authentik do not work here.** Whoever has the app that shows digits signs in with that.

**If it is broken off,** give the same command again. Whoever has come is here whole, the rest follows, and nobody comes twice. After the day it takes a new page and a new yes.

**If they have another sign-in name there by the next page,** the owner reads both, and with the yes they have that one here too. It takes the place of the one with which they came once you give the command. If the one here is the right one, the owner does not say yes: give it to them again in authentik, and have the list read again.

The one with which they came stays, and an app that is told sign-in names is told that one:
- **if such an app was told it already,** because they opened the app from here or have an account in it from here. It keeps their things under it, so it stays for good.
- **if such an app is open to another organization, or ever was.** It can have been told it of anybody, so it stays for everybody, and for good. Put the names right before you open the app to others.
- **if somebody else here has the new one, or nearly the same,** and keeps it. That can also be somebody who was ended here.
- **if they can change theirs in authentik themselves.** Turn that off first.
- **if they came before and stay behind this time, are disabled, or are gone from authentik.** Settle the first in authentik, and end whoever left here too.

The page asks the owner to look at each of them, and the command names them. If the one that stays is not their own, do not switch an app that is told sign-in names: with another person's they could find that person's things.

**The files** in the folder are one for the groups and one for each app, with those in them of whom the owner read, and who are here. It never writes over a file that is there with something else in it, and says which those are.

**To take it back:** until you give this command, do not give it, and the yes runs out. After it, an admin ends each person here. **Whoever was ended does not come again:** they can only be invited, and an app may take them for somebody new. In authentik nothing was changed.

**The login can read every password hash until it is removed.** Run [login-remove.sql](login-remove.sql) on the same day.

### Who has not come yet

Whoever was brought and has not signed in here since is listed in the console: **People** says how many there are, and "See who" opens them. An agent reads the same with `GET /api/v1/organizations/ORGANIZATION/not-come`. Whoever signs in goes off the list by itself, wherever in this Hallkeep it was.

- **Who can still come with their password** is there with the day until which it is good. After it they need a letter.
- **Who needs a letter** is marked already. Whoever may start a recovery sends it, to 100 people at once. Each link works once, for seven days. To send it is to say that you know these people.
- **Nobody is written to unasked,** and no agent writes to several. For one person an agent can start a recovery, which a person has to allow.
- **These letters count toward the 200 that an organization can send in a day,** with its invitations and recoveries. The page says how many can still go today, and what goes to these people is not there for invitations that day. When more are marked, the first in the list get theirs, and the others are named. `HALLKEEP_MAIL_LETTERS_A_DAY` makes it more.
- **Whoever has a role inside Hallkeep gets none of these.** Make sure that it is them, and start a recovery on their page: its link lasts an hour.
- Whoever came, left or got a role while you were marking gets no letter, and is named with why.
- **Whether a letter came is not seen here.** If somebody has none, stop it on their page and send another. If none comes again, ask whoever runs Hallkeep: they see whether the mail server takes it, and whether the person is disabled in the whole installation.
- **An owner whose password stays past its days** is named to the other owners, with what ends that.

From 30 days before the first password ends, the console's home says it as well. Where people come by a letter alone, it does so once they have been here for 60 days.

**Somebody was brought by mistake?** End their membership, as anybody else's.

## 5. Bring the groups and the apps

Everybody in a file has to be a member before: a plan with somebody else in it is refused, and names them. Whoever was brought is one. `hallkeep person invite` sends anybody else a link, and they are a member once they have used it.

This and all that follows needs a key for your Hallkeep. `hallkeep key create --owner` makes one at Hallkeep's own machine, and prints it once. Give it in `HALLKEEP_KEY`, with the address in `HALLKEEP_SERVER`: `hallkeep profile save` tries both and keeps them.

**For an app that comes for nobody,** write into its file whom it is for, in `access`.

Then the groups, which are in `groups-2.toml` and so on too when there are very many, and after them one app after the other:

```sh
hallkeep plan from-authentik/groups.toml       # says what it would do, and to whom
hallkeep apply PLAN                            # does just that
hallkeep plan from-authentik/app-wiki.toml
```

Read in each plan who gains the app. [Configuration files](../configuration-files/README.md) says all about plans.

Nobody notices anything yet. The app still asks authentik.

## 6. Keep the ids by which the apps know people

**Do not pass over this step.** An app has each person's things under an id that authentik gave it. **Until that id is kept here, the app takes them for somebody new,** and they find nothing of theirs, or do not get in at all. So once the apps are here, and before anybody opens one from here, give the command that brought the people once more, with the same `--move`:

```sh
hallkeep import authentik people https://authentik.example.com --authentik-database postgres://hallkeep_import@127.0.0.1:5432/authentik --move 019b5e0c-6b1f-7c52-8a43-0d6f1c2b7e90
```

It asks authentik again what it tells each app of each person, and keeps what is still as the owner read it. As soon as somebody opens the app from here, or has an account in it from here, their id is **for good:** it cannot be changed or given to anybody else afterwards. Until then a new page and a new yes put it right. If it is broken off, or if you bring more apps, give it again. After the day it takes a new page and a new yes, and what was kept stays.

| It says | What it means |
|---|---|
| **It knows 48 of 50 again** | The app finds 48 as who they were. The two others are named, with the reason and what to do. They would start from nothing in it |
| **It is also told a sign-in name, and 2 people are here with one that is not what they sign in with there** | The ids are right, and the app can still take somebody for another person by that name. Each of them is named above it, with why and what to do, and whoever is disabled in authentik or gone from it under a heading of their own. **Do not switch this app** where the name here is not their own |
| **It is also told a sign-in name, and 1 person wrote theirs themselves** | By authentik's log, which shows that they wrote the one that they have today. A name that an admin gave them does not count. An owner read it with their name and said yes to it. **Look whether it is their own before you switch this app:** with somebody else's they could find that person's things |
| **Of 3 people nobody can say whether they wrote the sign-in name themselves** | They are older than authentik's log, or it does not tell. It says where they are named: on the page that the owner read, or on a new one. **Look at them before you switch an app that is told sign-in names** |
| **Known to it by another id than authentik tells it today** | It was changed there after it was kept. **Do not switch this app:** they could find somebody else's things in it. Change it back there if it was a mistake. Otherwise make a new page, with the same command without `--move`: its yes puts right whatever the app was not told yet. What it was told stays, unless you [add the app anew](#an-app-that-was-told-of-somebody-too-early) |
| **No ids are kept** | The app takes everybody for somebody new. Do not move it before that is settled, unless it keeps nothing for each person |
| **Not here yet** | Its file was not applied. Apply it, and give the command again |
| **Look in the app itself whether it has these ids** | Three people, each with the id that was kept. **Do this for every app:** these ids are what authentik says that it tells. Only the app knows what it has, and nobody has asked it. [What each app needs](#what-each-app-needs) says where to see them |

Whoever opened the app from here before their id was kept is somebody new to it already, and only [adding the app anew](#an-app-that-was-told-of-somebody-too-early) puts that right. So let nobody try one before. **While the app is open to another organization, and for a day after it was closed to it, no ids are kept for it.** The page, `check` and the command say until when. Whoever came to it from there is somebody new to the app as well, and nothing here will tell you: **ask that organization, or look in the app, before you go on after that day.**

If days go by between this and the switch, make a new page right before it, with the same command without `--move`. The page names whoever has another id by then than the one that is kept.

**Now end the token,** where you made it, and `unset AUTHENTIK_TOKEN`. Take the login away from the database too.

An app that was told what people sign in as (`preferred_username`) goes on being told it, for those who came with it. If they get another one in authentik later, a new page and a new yes bring it here, but not once an app was told the one before.

## 7. Before you move an app

Make a new token as in step 1, put it into `AUTHENTIK_TOKEN` again, and hold the two against each other:

```sh
hallkeep import authentik check https://authentik.example.com wiki
```

**It says whether to switch the app.** For each person who can open it there, Hallkeep is asked whether it would tell the app the same id and sign-in name as authentik does today. The key has to be one that may manage apps, and no id is shown.

| It says | What to do |
|---|---|
| **Do not switch this app with the three settings alone** | It is told the same of everybody who was looked at, and it needs more on the day of the switch: the new name of a group, or a change to its own accounts. Nobody can see from here whether that is done. Note it, and check again with `--noted groups` or `--noted accounts`, as it says |
| ... these are not in the same groups | Somebody who can open the app is in a group there and not here, or here and not there. By it an admin could be none any more, or somebody else one. Put them into the same groups with the command that it gives, and check again. Only where it is meant to be so, give `--noted members` |
| ... it may be another app than the one there | Both have one short name and share no address. See [two apps with one short name](#two-apps-with-one-short-name). Only if you know that it is one app, give `--noted same-app` |
| **It can be switched** | It is told the same of everybody who was looked at, and you have noted what else it needs, as far as our templates know it. It says how many were looked at, and **how many were not, with their names: the yes is not about those.** They joined here meanwhile, or are no members here yet |
| **Do not switch this app**: none is kept | Give the command of step 6. If its day is over, the one of step 3: the new page says of whom it can be put right. Then check again. Let nobody open the app from here before |
| ... another one is kept than authentik tells it today | The same |
| ... the app was told of them from here already, with another sign-in name | Give them the name that they came with again in authentik: a new page names it. Or leave the app there. **To add the app anew does not help:** a name that an app was told stays, and its client id and secret would be gone for nothing |
| ... the app was told of them from here already | [Add the app anew](#an-app-that-was-told-of-somebody-too-early), or leave it with authentik |
| ... they came as somebody else than has their address there today | Two people have changed addresses. Give each the one here that they have there, and check again |
| ... a mapping tells the app another sign-in name than they sign in with | Hallkeep tells the one that they sign in with, and a new page does not change that. If the app knows people by that name, leave it with authentik |
| **Do not switch this app yet** | They can open it here, and it may know them from authentik. But there they have another address by now, or none of their own, or are disabled, or cannot open the app. Give them the address that they have there, end whoever left, and check again |
| **Whether it can be switched is not known** | It is behind a proxy, uses SAML or is a mere link, or authentik fails when it is asked. See in the app itself by what it knows people |

It ends with 0 only when each app can be switched, and otherwise with 11, with the whole answer on standard output. A script must not give `--noted` before somebody has read what it stands for. Without a name it passes over an app that is not here yet, and with its name that is no yes either. So name one app where a script asks.

**If the app is open to other organizations too, it says so, also beside a yes.** Nobody there was looked at. And whoever opened it only through one of them can be known to it by another id already, also when they are a member here. So ask those organizations, or look in the app, before you switch it.

**The id and the sign-in name are all that it compares,** beside what our templates know of an app. For one without a template, look first whether it keeps the address of its login too: then nobody is who they were until that is changed. An app that finds people by their address is told none from here until they have said that it is theirs.

Then it names whoever can open the app here and not there, with the reason. Whoever left meanwhile is disabled there and still a member here: end them here too. It also names who can open it there and not here, who is no member here yet, each with what to do next. Without the name of an app it goes through all of them, and through the groups.

People are found by their address. Whoever has none there, or has one that somebody else has too, stands under **Not compared**, and then it never says that there is no difference. Mend their addresses, and check again.

Then try the app without touching it, with `hallkeep try wiki`. It prints a link. Whoever opens it has to be somebody who can open the app: an owner without access reads that it does not open for them yet, though all is right.

## 8. Move it, and back

For each app you change **three settings, once: the issuer, the client id and the secret.** Nothing of authentik's can stay in them: Hallkeep takes no secret that it did not make, since one from elsewhere could be guessed. The three old ones are your way back for as long as authentik runs.

1. Make sure that an admin of the app gets in without any login server. The app's own documentation says how.
2. Write down what the three are now, with the names of the settings that have them. `look` named the settings, if it knows the app.
3. **Read first [what each app needs](#what-each-app-needs),** also when `check` said yes. Then make the new secret with `hallkeep app new-secret wiki`, which prints all three and each of those addresses, and put them where the old ones were. It makes none before the ids of step 6 are kept, and neither does the button in the console. A file with a secret in it gives an app that is here none before that either. An app that the file adds does get it, and the plan says what comes before you use it. When only some have one, it says how many it knows again: `check` names the others. Change the connection that the app has. A second one beside it has a redirect address of its own, and may give everybody a second account. An app that was connected without a secret gets none: `hallkeep app show wiki` has what you need.
4. **If `look` said that the app cannot use PKCE,** let it do without, before you change the settings: `hallkeep app change wiki --pkce false`. Nobody gets in otherwise, with "This app has to use PKCE". Do it for no other app: PKCE is what makes a stolen code of a sign-in worth nothing. If the app has no secret at authentik either, it needs one here, and `look` says how.
5. **If the app gives rights by a group's name, write the new name of the group into its settings:** `check` has both. Otherwise its admins are none from their next sign-in on, and nothing says so. Write down the old one for the way back.
6. Let one person sign in who is no admin, and see that they find what is theirs. **Then an admin,** and see that they still are one. Both sign out of the app first, or do it in a private window: whoever is signed in goes on as before, and that hides what is wrong.

**Tell your people before the first app:** the sign-in page looks different, and asks for a passkey first. Their password from before is under "Another way". There they type their email address, not the username that they had at authentik. Whoever had an app that shows digits uses the same entry, though it still has authentik's name. Recovery codes from authentik do not work.

### What each app needs

Each of these was moved there and back by this guide, with an authentik 2026.11: two people came to it by authentik and one of them left something in it. It was there again for them both times, and the app had the same accounts as before. They said yes when Hallkeep asked whether their address is theirs. Whoever says "Not now" there is told to the app without one, and some apps let nobody in then.

| App | It knows people by | What you change | What else |
|---|---|---|---|
| Grafana 13.4 | the id that it is told | `client_id`, `client_secret`, and in place of the issuer `auth_url`, `token_url` and `api_url`, with `jwk_set_url` if you have set it | **The group that makes admins has its new name in `role_attribute_path`:** step 8.5. The ids stand on no page of it: they are `auth_id` in the table `user_auth` of its database. It says "User sync failed" of an id that it does not know. **With another person's id it opens that person's account,** and says nothing: so do not go on without the yes of `check` |
| Paperless-ngx 3.6 | the id, together with the `provider_id` of the connection | in `PAPERLESS_SOCIALACCOUNT_PROVIDERS`: `client_id`, `secret` and `server_url` | **Leave `provider_id` as it is,** also when it says "authentik": it stands in the redirect address too. If somebody is asked to complete a form with a new name, they must not: that makes a second account. Go back, and run `check` |
| Gitea 28.5 | the id, together with the authentication source | in the same authentication source: Client ID (Key), Client Secret, OpenID Connect Auto Discovery URL | It cannot use PKCE: step 8.4. **Leave the name of the source as it is:** it stands in the redirect address. The new name of the group for administrators, if one is set there: step 8.5. An admin sees each id on the person's page, as "Authentication Sign-In Name" |
| Forgejo 17.0 | the same | the same | The same |
| Portainer 2.45 | the name that "User identifier" picks, and nothing else. Here it was the address | Client ID, Client secret, Authorization URL, Access token URL, Resource URL, and Logout URL if it is set | It cannot use PKCE: step 8.4. It keeps no id, so whoever comes with somebody's name there is that person: look that each has the same one here |
| Nextcloud 35.0, with `user_oidc` | the id, together with the provider in its list | in the same provider: Client ID, Client secret, Discovery endpoint | Nothing. **Do not remove the provider and add another:** everybody would be somebody new |
| Immich 4.0 | the id | `issuer_url`, `client_id`, `client_secret` | Nothing |
| GitLab 19.7 | what `uid_field` names, together with the name of the provider. **Look first what it is:** authentik's own guide sets it to `preferred_username`, the sign-in name. Without it, it is the id | in the entry of `omniauth_providers`: `issuer`, `identifier`, `secret`; then reconfigure | **Leave `name` and `uid_field` as they are,** also where our template has `sub`: with another one everybody is somebody new, or is joined by their address if `omniauth_auto_link_user` is set. Hallkeep tells the sign-in name of whoever came with one, and `check` compares it. Whoever joins here later has none, and cannot get in by it. The sign-in page is there before GitLab has read the new settings: wait until reconfiguring is done, before anybody signs in |
| Home Assistant, with `auth_oidc` 1.4 | a hash of the issuer and the id | `client_id`, `discovery_url`, and `client_secret` if it is set | **It gives everybody a second account, without a word, unless its file of accounts is changed too,** and so again on the way back. See below. It has only hashes, so nobody can compare the ids by eye |
| Vaultwarden 1.38 | the issuer and the id together | `SSO_AUTHORITY`, `SSO_CLIENT_ID`, `SSO_CLIENT_SECRET` | **It refuses everybody who was in it until its own link to the old login is changed,** and so again on the way back. See below |

**Vaultwarden** says "Existing SSO user with same email", for a moment only; its log keeps it. There are two ways, and each was tried. The master passwords and all that is in the vaults stay as they are.

- **On its admin page** (`/admin`, for which `ADMIN_TOKEN` has to be set): under Users, press "Delete SSO Association" for each person, after you have changed the three settings. It has you type each address. At their next sign-in it links them anew, by their address. So that has to be the same in Vaultwarden as at the login: if a colleague has somebody's old address by now, they would get that person's account. And the login has to say that it is verified, and `SSO_SIGNUPS_MATCH_EMAIL` must not be off. Hallkeep says so of an address once somebody has said that it is theirs. authentik says it only with a mapping of your own, so without one go back by the database. Do it for all at once, and let them sign in soon: until then the account goes to whoever comes with that address.
- **In its database,** for many people. Stop Vaultwarden, keep a copy of the database, and change the issuer that stands before each id. authentik's issuer ends in a slash, and one more stands between it and the id:

  ```sql
  UPDATE sso_users SET identifier = replace(identifier,
    'https://authentik.example.com/application/o/vaultwarden//', 'https://login.example.com/');
  ```

  For the way back, the same with the two changed for each other.

**Home Assistant:** the integration knows a person by a hash that the issuer goes into, so with another issuer nobody is who they were.

1. Under `auth_oidc` in `configuration.yaml`, write `require_existing_user: true` under `features`. Whoever it does not know is refused from then on, in place of getting a second account. Take it out again when you are done, if new people are to get in by themselves.
2. Get the ids that authentik tells it, one on each line. This is for a provider whose Subject mode is "Based on the User's hashed ID", as it is when nobody chose otherwise. For the others, take `pk`, `uuid`, `username` or `email` in place of `uid`. With more than 100 people, do it again with `page=2` and so on, and `>>`.

   ```sh
   printf 'header = "Authorization: Bearer %s"' "$AUTHENTIK_TOKEN" |
     curl -sS -K - 'https://authentik.example.com/api/v3/core/users/?page_size=100&page=1' | jq -r '.results[].uid' > ids.txt
   ```

3. Change `client_id` and `discovery_url`, and stop Home Assistant. If `client_secret` is there, it gets the new secret. If the app has none here, take that line out: the integration would send Hallkeep the one from authentik. It writes its file of accounts anew as it stops.
4. Put the new issuer in place of the old one, with [home-assistant.py](home-assistant.py). authentik's issuer ends in a slash, Hallkeep's does not. Then start it. Run it as root, or as whoever Home Assistant runs as.

   ```sh
   python3 home-assistant.py /config/.storage/auth https://authentik.example.com/application/o/home-assistant/ https://login.example.com < ids.txt
   ```

It keeps the file from before beside it, and names whoever has an account and no id in the list. If somebody signed in too early and has two accounts, the one that Home Assistant made first is theirs. If that one has to be changed, it changes nothing yet, and says by their IDs which to keep and which to remove. Do that before you go on. **Go by the ID, not by the name:** the two can have the same one, and the wrong one takes everything of theirs with it. For the way back, the same with the two issuers changed for each other. Keep `ids.txt` for that. Whoever came to Home Assistant from here first has no account at authentik, and is named then.

**For an app that is not in the table,** let one person try who has little in it.

An app behind a front check, where a proxy asks Hallkeep who somebody is before it lets them through, has none of the three. There it is your proxy that changes: make its key with `hallkeep front-check new-key wiki`, and [the front check](../front-check/README.md) says what the proxy needs. The way back is the proxy's old configuration.

**End whoever leaves in both, at once,** as since step 4: an app that has moved no longer asks authentik.

**Back:** the three old values that you wrote down, in the same settings, and the old names of groups if you changed any. authentik knows nothing of the move, so they work at once, and for as long as it runs. So keep it running, and the app in it, until you are sure of the last one.

End the token when you are done with `check`.

## Two apps with one short name

By its short name an app here is taken for the one in authentik. Where the two share no redirect address, the page asks an owner until one has said yes to it, and the command and `check` say it each time. An address on people's own machines, such as `http://localhost:8000/`, does not count: many programs have the same. **It is one app if people find the same things in it at both addresses:** then go on, and give `check` `--noted same-app`.

**If they are two,** the one here would be told of people by the ids of the other, and could take somebody for somebody else. So the owner does not say yes, and you give the one here another name, before you apply any file from there:

```sh
hallkeep app change wiki --name handbook
```

People notice nothing of it. Write the new name into your own files that have the old one. Then make a new page with the command of step 3.

**If the ids were kept already,** let nobody open it, and add it anew under another name: `hallkeep app remove wiki --for-good`, then `hallkeep app add handbook`, or its own file with that name. It gets a new client id and secret, and what was set for it here is gone. Whoever used it before is who they were.

## An app that was told of somebody too early

Somebody opened it from here before its ids were kept, or an id was changed in authentik since. The app then goes on being told the wrong one, for as long as it is here. So add it anew. With Grafana this was tried, and everybody was back in their old account.

**Not where it is their sign-in name that is another by now.** That one stays when the app is added anew too, and they would get no id at all. `check` tells the two apart. Give them the name of before again in authentik, or leave the app there.

1. `hallkeep app remove wiki --for-good`. If the app was switched already, put authentik's three back into it first.
2. Plan and apply its file again: step 5.
3. Make the login for authentik's database once more, as in step 4, and a token as in step 1: step 6 took both away.
4. Keep the ids: step 6, after a new yes if the day is over. Then go on with step 7.

It costs this: the app has a new client id and a new secret. What was set for it here beside its file is gone, such as access that somebody gave by hand. Whoever is not in authentik any more gets no id from there again. And an account that the app made for somebody meanwhile is still in it. **Look first whether they put something into it,** and have them move that to their old one. Then remove it there.
