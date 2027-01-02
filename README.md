# Hallkeep

An open source login server for companies and for the apps they build, written in Rust.

**Status: not ready to use.** What works so far: you set it up, make a passkey, sign in and sign out. You can invite people, add apps and say who may open them, from the command or with the API, and people sign in to the apps with OpenID Connect. Signing out of Hallkeep also ends the sign-ins to apps that were begun from there, unless an app is set to outlast it, and tells each app that wants to know.

This page is how to begin. The others are in [docs](docs), and all of it is at https://github.com/Zabaca/hallkeep:

- [an app of your own](docs/apps/README.md), with [a page for the agent that adds it](docs/apps/agents.md) and [an example](examples/app/README.md), [an app and its sign-in, with Grafana](examples/grafana/README.md), and [apps that have none of their own](docs/front-check/README.md)
- [the setup of an organization in a file](docs/configuration-files/README.md)
- [a company's own login, by SAML](docs/saml-login/README.md), which is new and not audited
- [agents, and what waits for a person](docs/approval/README.md), and [Hallkeep for an AI model](docs/mcp/README.md)
- [what each role may do](docs/roles.md), and [the words used here](CONTEXT.md)
- [updating, and going back](docs/updating.md)
- [backups, and what to do after a restore](docs/backups.md)
- [when the key ring is lost](docs/signing-key.md)

## Try it

With Docker and a browser on the same machine:

```sh
docker compose up
```

The first time it builds Hallkeep, which takes a few minutes. Then it prints a link. Open it, name your organization, and make a passkey. The link is good for one use and for one hour, and whoever reads the logs of the container can see it.

What the database holds encrypted can only be opened with the key ring, which was made at the first start and is in a volume of its own. Before you keep anything in this Hallkeep that you would miss, copy the key ring to a safe place that is not the database or its backups:

```sh
docker compose cp hallkeep:/var/lib/hallkeep/key-ring ~/hallkeep-key-ring
```

If that volume is ever lost, `docker compose up` makes a new key ring, and Hallkeep says `key_ring_wrong` and does not start. Then put the copy in its place, from another terminal. This writes over the key ring that is there:

```sh
docker compose run --rm -T --no-deps --user 65532 --volume hallkeep_key-ring:/key-ring \
  --entrypoint sh postgres -c 'cat >/key-ring/key-ring' <~/hallkeep-key-ring
docker compose restart hallkeep
```

When there is no copy, [docs/signing-key.md](docs/signing-key.md) says how to go on, and what is lost.

[examples/grafana](examples/grafana/README.md) goes on from here: it adds a real Grafana to this Hallkeep, which people then sign in to with their passkey.

An app that has no sign-in of its own can be closed too: the proxy in front of it asks Hallkeep about each request. [docs/front-check](docs/front-check/README.md) has the configuration for nginx, Caddy, Traefik and Envoy.

Without Docker you need Rust and an empty Postgres (18 or later; it is tried with 18 and 19):

```sh
cargo build
target/debug/hallkeep key-ring new key-ring
export HALLKEEP_DATABASE_URL=postgres://name:password@localhost:5432/hallkeep
export HALLKEEP_KEY_RING_FILE=key-ring
export HALLKEEP_PUBLIC_ADDRESS=http://localhost:8080
target/debug/hallkeep serve
```

It prints the link to standard output and keeps it out of its own log. For anything but trying it out, the public address is an `https` one that stays the same for good, with a proxy in front that speaks `https`. `hallkeep serve --help` lists the settings, and each of them can come from a file too.

**The proxy in front.** Hallkeep limits how often something can be tried from one address (IPv4) or one /64 network (IPv6). Behind a proxy all requests come from the proxy's address, so tell Hallkeep which addresses are your proxies: `HALLKEEP_PROXIES=10.0.0.5`, or a network such as `10.0.0.0/24`, with commas between several. It then takes the visitor's address from `X-Forwarded-For`, which each proxy has to add its visitor to at the end: Caddy and Traefik do, and nginx does with `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;`. Name only machines that are yours, since whoever is inside a network you name can say they are anywhere. Nobody is believed until you set this, and then everyone counts as one address, so a stranger who tries a lot is in the way of all who are new to their browser. Apps and agents with the right secret or key are never held back. Hallkeep says so once in its log when a header comes from a proxy that it was not told of.

**Long requests, all at once.** Of requests that are still being sent, one copy keeps up to 32 MB together, and 8 MB of that from one address (or one /64 network). The first 8 KB of each do not count, and everything that people and apps send to sign in fits into those, so this holds up nobody's signing in. It is felt by whoever sends large configuration files: a hundred people in an office behind one address have room for two of the longest at the same moment, or for seven of 1 MiB. Behind a proxy that was not named in `HALLKEEP_PROXIES` everybody is that one address, so all who come through it share its 8 MB. When there is no room, the request that has taken the most of it for the longest is ended with status 503, and so is one of which less than 8 KB come in five seconds. Nothing was done then, and it can be sent again.

**Open connections.** How many browsers, apps and agents one copy lets be connected at once goes by the memory it may have: 560 with 256 MB, 1,700 with 512, and 4,000 from 1 GB on. It says so when it starts, and warns below 192 MB. What it may have it reads from the limit of its own container or service, or else from what the machine has. A limit that is set around its container, such as on a whole pod or task, is not seen from inside: where that is the only one, set `HALLKEEP_OPEN_CONNECTIONS`. It sets another number: have 230 KB for each, and 130 MB for all else. When there are more, whoever has the most makes room, and when nobody has many, whoever has kept Hallkeep waiting longest: a browser then connects again by itself. For each one the system keeps little of what comes and goes, so over a long way a long file takes its time: at 100 ms there and back, 1 MB to Hallkeep takes about 4 seconds and 3 MB about 12. A request may take 20 seconds, and one to the API 15. Its address and headers may be 32 KB together: more gets status 431 with nothing in it, so the browser shows a page of its own. It is nearly always cookies, and clearing those of the site helps. A proxy beside Hallkeep takes that way for it.

**Connections to Postgres.** One copy of Hallkeep opens up to 20, or what `HALLKEEP_DATABASE_CONNECTIONS` says (8 at least). Two fifths are kept for people who sign in. A fifth each is for changes, for what the API reads and for finding out who calls it, so changes and lists, however many, keep nobody from signing in, and no organization has more than half of what the API reads with. Postgres allows 100 in all unless it is set up otherwise, and a small hosted one often far fewer: `SHOW max_connections` tells. Take what it allows, leave out ten for yourself, for commands and for backups, and what other programs use, and divide the rest by the number of copies. Count one copy more, because the old and the new one run side by side during an update. So with 100 and three copies, 20 each is good; with 30 and one copy, give 10.

**After an update.** Where two people have one id at two accounts of a service with SAML, each given by hand, neither gets in there until somebody who may change both says that both keep it: `hallkeep saml give-id APP --person ADDRESS --id-there ID --at-other-accounts kept`, or `"at_other_accounts": "kept"` with `POST /api/v1/organizations/{organization}/apps/{app}/saml/people`. The first answer names whom to add with `--was`, or in `was`, and then it is done.

**Memory.** Allow 512 MB for one copy, and 1 GB when not everybody who may read an organization is trusted. At rest the image holds 38 MB. With 40,000 people in one organization it held some 300 MB at most: 50 people signed in with a password at once, while agents exported, listed and planned without a pause. With 1,600 people that was 128 MB, and 142 at 216 connections, so 256 MB were enough there. Of this, each password that is checked takes 19 MB, four at once at most. Many more open connections come on top, and what they take is not in these numbers. If you build an image of your own, or run the program without one on Linux, set `GLIBC_TUNABLES=glibc.malloc.arena_max=1:glibc.malloc.mmap_threshold=1048576:glibc.malloc.hugetlb=1`, all three, as the image does. A `GLIBC_TUNABLES` of your own replaces the image's without a word, so repeat the three in it. Without them it held up to three times as much, and was ended at both limits ([what was measured](docs/numbers.md#memory)).

**Apps in a private network.** Hallkeep tells an app that someone signed out at the address that was given for it, if one was. Admins write those addresses, so it reaches public ones only. If apps of yours are in a private network, name that network: `HALLKEEP_OUTGOING_NETWORKS=10.20.0.0/16`, with commas between several. Whoever may add an app can then have Hallkeep send such a message to anything in there, so name no more than you need. The same goes for the metadata of an app that uses SAML, which is asked for where an admin says it is, and for an app whose accounts Hallkeep looks after, which is asked at the address that was given for its SCIM. An admin of any organization here can give such an address. The setting also lets an organization name a mail server of its own in there, which is reached only at port 25, 465, 587 or 2525. The mail server of your own settings can be anywhere without it. Programs that people let in as agents have a setting of their own, `HALLKEEP_PROGRAM_NETWORKS` ([docs/mcp](docs/mcp/README.md)). A proxy for outgoing requests is not used. When an app cannot be told, Hallkeep goes on trying for a day, and `hallkeep audit` says which app it is, what is wrong and since when, from the second try in a row that failed. Its own log says so from the first.

**Mail.** Hallkeep sends invitations through a mail server that you name with `HALLKEEP_MAIL_HOST` and `HALLKEEP_MAIL_SENDER`, and mostly `HALLKEEP_MAIL_LOGIN` and `HALLKEEP_MAIL_PASSWORD`, or `HALLKEEP_MAIL_PASSWORD_FILE`. It insists on TLS, from the first moment on (port 465). `HALLKEEP_MAIL_SECURITY=starttls` is for port 587, and `none` sends letters open, for a server on the same machine or network. A certificate authority that you add to the machine counts once Hallkeep has started again. `hallkeep test-mail you@example.com`, with the same settings, sends a letter and says in plain words what is wrong when it does not go. Without a mail server nothing is missing but the letters: whoever invites somebody gets the link to pass on.

With Docker, put the same settings in a file called `.env` beside `compose.yaml`, one on each line, such as `HALLKEEP_MAIL_HOST=smtp.example.com`, and type `docker compose up` again. `docker compose exec hallkeep hallkeep test-mail you@example.com` then tries them.

**How many letters at once.** Find out how many connections at once your mail server takes from one login or one address, and set `HALLKEEP_LETTERS_AT_ONCE` to that, divided by the number of copies of Hallkeep. Its documentation says it, or whoever runs it: Exchange Online takes 3 for each mailbox and [no more than 30 letters a minute](https://learn.microsoft.com/en-us/defender-office-365/outbound-spam-sending-limits-troubleshoot), Postmark asks for 10 at most, an Exchange server of one's own takes 20, and Postfix 50 (`smtpd_client_connection_count_limit`), if nobody changed them. Leave some out if other programs use the same login. It is 10 when you say nothing, and 2 at least, so two copies need a server that takes 4. **This matters for more than speed:** a mail server that is asked for more turns letters away, mostly with 421 or 432. Those are tried again and come later, and only a letter to somebody can be turned away. So whoever asks for codes for themselves and for somebody else in the same second can tell from late ones whether that address is known here. Hallkeep does not find the number out by itself, since that would tell the same. When a mail server says that this is why, the log says so, once an hour at most, with how many it took and a number to try. After a 421 that gives no reason it says that this may be why, and names no number. A server that only hangs up, or answers something else, is not known for it. **A number that fits closes this only while a letter takes less than about two seconds,** above all with 2 or 3 set: when letters that take longer fill the places, no new ones go until some have ended, and only letters to somebody can take that long. What helps is a mail server that takes letters at once and sends them on by itself, such as a Postfix of your own beside Hallkeep. If the old and the new copy run side by side during an update, they ask for twice as many meanwhile.

What a small number costs is time. A fifth is for invitations and letters to admins, one at least, which wait for each other there. The rest is for codes to sign in and recovery links. Half of that goes out each second, all in the same moment and whether anybody has the address or not: otherwise somebody could hear from when their own letter comes whether another address is known here. When a mail server takes longer than two seconds for a letter, it can see up to twice as many connections. A code is good for ten minutes from when it was asked for, so when more people ask at the same moment than get one in ten minutes, the last ones have to ask again:

| `HALLKEEP_LETTERS_AT_ONCE`, one copy | Codes and links a second | The last of 500 people who ask at once waits | In ten minutes |
|---|---|---|---|
| 3 | 1 | 9 minutes, but about 17 through a mailbox of Exchange Online | 540, but 300 through a mailbox of Exchange Online |
| 10 | 4 | 2 minutes 20 seconds | 2,100 |
| 20 | 8 | 1 minute 10 seconds | 4,300 |
| 50 | 20 | half a minute | 10,800 |

They go in turn: one from each network that asks, or from each person who is signed in, and a network that had its turn goes behind all that did not. So a flood holds up others by one letter for each network that it comes from, however many it asks for: with 10 letters at once and 40 networks a new code comes ten seconds later, with 1,000 networks four and a half minutes. With 3 letters at once it is 43 seconds for 40 networks. Signing in with a passkey or a password needs no letter. For these turns an IPv6 network is a /48, so a flood from a neighbour in the same /48 does hold you up. A letter that failed has a place of its own when it is tried again: one in ten is for those, so mail servers that turn a first try away on purpose do not keep a code from anybody while a flood goes on. In our test, with a flood from 60 networks, it came after 19 seconds. A mail server that says nothing for a minute holds up a new code by up to about 45 seconds. Letters through a mail server that an organization named itself do not count.

**Where people sign up by themselves.** An organization can let anybody with an email address sign up to an app of its own. Each of them gets a letter with six digits first, and those letters go out through your mail server. While people wait who sign in, letters to people who sign up have a quarter of the places for codes, so strangers hold up nobody who is known here. Three settings are yours, for all apps:

- `HALLKEEP_SIGN_UP_LETTERS_A_DAY` is how many letters one app sends to people who have not typed their digits: so many at once, and as many more in a day. It is 1,000 if you say nothing, so on its first day an app can send 2,000. All apps together have three times as many of both, so set it by what your mail provider lets you send: 6,000 on the first day and 3,000 on each after it. When all of that is used up, an app that has little open still sends a tenth of its own, so with many such apps the first day can bring up to 9,000. Letters whose digits were typed are not among these. One network has an eighth of an app's. While more than half is used up, all networks of one IPv6 site (a /48) have a fiftieth together. When none are left, nobody new signs up to that app for a while, and whoever is known signs in as always. An office of 100 people behind one address needs 1,000 to get in on the same morning. The log says `sign_up_letters_used_up` while people wait because of it, at most once in ten minutes.
- `HALLKEEP_SIGN_UP_THROWAWAY_DOMAINS` turns away addresses at services that give one to anybody for a few minutes. It is off. `*` takes in the list that comes with Hallkeep, `bad.example` adds a domain and all below it, and `!good.example` is taken after all, with commas between them. It stops whoever does not think about it, and nobody who buys a domain.
- `HALLKEEP_SIGN_UP_SHARED_DOMAINS` names domains at which many people have an address who have nothing to do with each other, such as an internet provider's. Hallkeep knows the large ones. At any other domain so many sign up at once: 120 from one network and then one each 10 minutes, and 500 from everywhere and then one a minute. The log says `sign_up_domain_used_up` when one network has used up the first. Nobody joins an organization by an address at a domain that you name here.

The two lists can be files, one domain on each line: `HALLKEEP_SIGN_UP_THROWAWAY_DOMAINS_FILE` and `HALLKEEP_SIGN_UP_SHARED_DOMAINS_FILE`. Whoever opens an invitation is held up by neither.

**Domains of an organization.** An organization can show that a domain is its own, by a TXT record that Hallkeep looks for, and can then let whoever has an address there join where it is a customer of your app. Hallkeep asks the name servers that its machine asks anyway, and believes them: it does not check signed answers (DNSSEC), so whoever answers in their place can make a domain look proven. Run it with name servers that you trust. The value of the record names your server, and whoever sets one has to see that it is the address where they are signed in.

Whoever manages the app says who can sign up to it:

- `hallkeep app sign-up wiki --only northwind.example` takes only addresses at that domain, and none below it. Say it once for each domain. The page tells everybody that only certain domains can sign up, and not which. Whoever is known here shows the address by a code again, since they may have left that company. `--all-domains` takes every address.
- `hallkeep app sign-up wiki --wait` lets nobody open the app until somebody in the organization of those who sign up gives them access. Its admins get a letter when the first one waits, and find them in the console or with `hallkeep access-request list`. `hallkeep access-request decline --domain bad.example` says no to all from one domain who signed up by themselves. `--no-wait` ends the waiting for whoever comes next. Whoever waits already goes on waiting, and the command says how many do.
- `hallkeep app sign-up wiki --own --keeps-apart` has each who signs up make an organization of their own, as its owner, with the app open to it. They are customers of the app, and `hallkeep app customers list wiki` says which there are. `--keeps-apart` is your word that the app keeps its customers apart by the claim `organization`, [as its guide says](docs/apps/README.md#customers-who-sign-up-by-themselves). Without it Hallkeep refuses. Nobody waits for a yes there, so it does not go together with `--wait`. `--one-for-all --owner ops@example.com` has whoever comes next go into one organization again.

The console has the same on the app's page, under "Signing up", and a [configuration file](docs/configuration-files/README.md) in `[apps.wiki.sign_up]`.

Neither holds up somebody who was invited there. An agent waits for a person's word before it lets more people sign up, and before it lets in somebody who came by themselves.

An organization can have 500 open invitations. It sends at most 200 letters a day through your mail server, or as many as `HALLKEEP_MAIL_LETTERS_A_DAY` says, and 5 of those to one address. A recovery that an admin starts for somebody counts as one of the 5. When a mail server is given a letter and does not say whether it took it, the letter may have arrived: it is sent twice more at most, two and six hours later, and each time counts. Links that are passed on by hand have no limit but that of open invitations. Neither do letters through an organization's own mail server, if it gave Hallkeep a login for that. Without a login they count like yours: that server could be your own, under another name.

**Whose an address is.** Apps are told only an address that is known to be the person's. A letter from your mail server shows it, when somebody new joins by its link. A link that was passed on by hand shows nothing, nor does one that went through a mail server that an organization named itself, because its admins may read what goes through there. In both cases the person can show it with a code by mail, on the page of their apps or the one about how they sign in, when Hallkeep has a mail server of its own. You can say it yourself too, on the machine that Hallkeep runs on: `hallkeep vouch robin@example.com` says who has that address and where it comes from, and with `--yes` it is theirs. Look at both first: an admin can invite any address and accept the link themselves, and can show any address of their people. Whoever reads the mail that comes there will be able to sign in as that person. It counts in every organization, so no admin can vouch, and the audit log of each says that you did. An address that only an organization shows, and the person never gave, can be vouched for when they belong to no other organization. `--take-back` undoes it, and signs them out everywhere.

A letter shows who reads the mail that comes there, and not whose address it is: an admin can invite a mailbox of their own and pass the link on. So whoever joins another organization is shown all that lets somebody in as them, but for what they have just signed in with: other passkeys, a password, a second step, other addresses. They tick what is theirs. The rest stops working, everywhere, and they are told so before. On their other devices they sign in again whatever they ticked, because what somebody got in with as them can be gone by then. An address that somebody did not tick can be shown to be theirs again by a code. Without a mail server that takes your word: `hallkeep vouch` says that they gave it up and when, so ask them and nobody else before you say `--yes`.

A mailbox can be somebody else's later, such as reception@example.com. So whoever belongs to no organization any more is not let back in by a mailbox alone. When their address is invited again, the page asks: sign in as they did before, or join as somebody new, whom your apps do not know from before. Whoever is new takes the address over. `hallkeep vouch` moves it in the same way, and says first whose it was. Somebody who is disabled keeps their address.

**Somebody who is here as two people.** Whoever belonged only to an organization that ended belongs nowhere until it is back. If they signed up elsewhere meanwhile with the same address, they are somebody new there, and the address leads to that one. `hallkeep end-organization NAME --take-back` names everybody for whom this may be so. It cannot know it: an admin can have typed an address of somebody else's when they invited, and passed the link on. So ask both whether they are one person. Write to the address itself, and ask whoever reads there. Ask the person in the organization by another way than that address: through an admin there who knows them, or by a call. Each gains something by a yes, so neither is enough alone: whoever reads the mail could sign in as the person in the organization, and that person would get an address that may never have been theirs. If one says no or cannot be reached, change nothing. Both can stay as they are, and whoever is in the organization can still have a passkey or a password there. If both say yes, and the address is to lead to who they were before:

1. `hallkeep vouch robin@example.com` says who it counts for now, and what they are in each of their organizations. If that says they are the only owner somewhere, or signs in by that address alone, nobody gets in as them afterwards. So see to it first that another owner is there, and that the new one has a passkey. For an only owner who is shut out all the same, `hallkeep recover-owner --organization NAME` prints a link.
2. `hallkeep vouch robin@example.com --take-back` takes it from the new one. They are signed out everywhere, and their apps are told no address of them. It asks nothing before it does so.
3. `hallkeep vouch robin@example.com --organization northwind` says who would get it in the organization that is back. Whoever reads the mail there can then sign in as them, in every organization. Look at the name once more before you say that you are sure, in the way that it tells you. When it refuses, because they never gave the address themselves or several people there have it, the address is nobody's: give it to the new one again, with the short name of their organization in the same command.

Apps are told the name that the organization shows of somebody, and the address that it shows once that is known to be theirs. Until then they are told no address, also when the person has shown another one to be theirs, and the page of their apps says so. When an admin changes the address, apps see none until the new one is known to be theirs. Vouch for your own after setup, for apps that let nobody in without an address.

**The accounts that people have in apps.** Where an app has its own account for each person and takes SCIM 2.0, Hallkeep can make, change and close them. Nothing is done in the app until somebody has seen what it would be and said yes to it:

- `hallkeep provisioning connect wiki --address https://wiki.example.com/scim/v2` asks for the token that the app makes for this, without showing it, and tries it at once. `--token-file FILE` reads it from a file, or from standard input with `-`. It is never an argument.
- `hallkeep provisioning preview wiki` reads the app's list and says in numbers who would be made, changed and closed, and about whom somebody is asked. `hallkeep provisioning lines wiki` names them.
- `hallkeep provisioning agree wiki` says what a yes to the whole covers, and the command that says it. What would be deleted for good takes a yes of its own.
- `hallkeep provisioning waiting wiki` lists whose account waits for a person, and `hallkeep provisioning answer wiki robin@example.com` what a yes would mean, with the command that says it.
- Until somebody says that the workspace at the app is this organization's alone (`hallkeep provisioning workspace wiki --own`, which says first what follows from it), a person is asked about each account whose person loses the app, and none is deleted.
- `hallkeep provisioning again wiki` has what the app refused, or what was given up after a day, tried again.
- `hallkeep provisioning remove wiki` says how many accounts stay as they are, and with `--yes` leaves the app alone.

The command has a key, so these are an agent's requests. A yes to a preview or to an account, and saying whose a workspace is, wait for a person, who is shown a page to allow it on. What the app says of an account is shown to people, and to no key.

**Another organization.** `hallkeep organization create "Southwind" --owner sam@example.com`, on the same machine, makes one and prints a link for its first owner. The link works once and for seven days, also for someone who belongs to another organization here.

Then add an app, from another terminal on the same machine with the same variables. With Docker, type `docker compose exec -e HALLKEEP_KEY hallkeep hallkeep` where this says `target/debug/hallkeep`, and leave `HALLKEEP_SERVER` as it is:

```sh
target/debug/hallkeep key create --owner
export HALLKEEP_SERVER=http://localhost:8080
read -rs HALLKEEP_KEY && export HALLKEEP_KEY    # paste the key here, and press Enter
target/debug/hallkeep app add wiki --redirect https://wiki.example.com/callback
target/debug/hallkeep group add staff
target/debug/hallkeep access grant --app wiki --group staff
target/debug/hallkeep person invite sam@example.com --group staff
target/debug/hallkeep audit
```

For an app that Hallkeep knows, `hallkeep app add --template grafana --blank app_url=https://grafana.example.com` says what to put where, in that app's own words (`hallkeep app templates` lists them).

`app add` prints what the app's own settings page asks for. An app that takes the address of its login server and finds the rest itself needs only that, the client id and the secret.

A letter brings Sam the link when Hallkeep has a mail server. Without one, add `--hand-me-the-link`: a key could let itself in with it, so the command prints a page where you say yes first, and the link to pass on.

`read` waits for the key and shows nothing, so that the key is in no history of the shell. `hallkeep profile save` then keeps both for the next time, in a file that only you can read. In the container there is no place for that file: keep the key in your password manager, and begin with the `read` line in each new terminal.

All of it can be kept in a file as well: `hallkeep export` writes what is there, `hallkeep plan` says what a changed file would do and to whom, and `hallkeep apply` does just that. [docs/configuration-files](docs/configuration-files/README.md) goes through it.

If you have an authentik, `hallkeep import authentik look` says what of it can come, and writes its groups and apps as such files. [docs/moving](docs/moving/README.md) goes through that, and says what does not come yet.

The key above may do everything. An agent gets one of its own, `hallkeep key create deploy-agent --role admin`, and what could hand over your organization, such as making someone an admin, then waits until a person allows it. [docs/approval](docs/approval/README.md) says what waits, and how to end an agent. An AI model can use Hallkeep directly, by the Model Context Protocol: `hallkeep mcp` with a key, or `/mcp` with your own sign-in. [docs/mcp](docs/mcp/README.md) shows both.

These commands take `--json`, and their exit code says what kind of thing went wrong (`hallkeep --help`). Programs can call the API themselves: a running Hallkeep describes it at `/api/openapi.json`, and [docs/api/openapi.json](docs/api/openapi.json) is the same text.

**What an app is told.** An app asks for what it wants to know of a person, by scope: `profile` is their name, `email` an address they have shown to be theirs, `groups` the short names of their groups, and `roles` what they are in the app. Without asking, it is always told through which organization they came, in the ID token and at userinfo:

```json
"organization": { "id": "0197f3c2-7d1e-7c55-9a43-5b1f0c6e2d10", "name": "northwind" }
```

That is the one organization in which they were given access to the app. It stays the same for as long as the app keeps them signed in, and no other that they belong to is named. An app that is open to several organizations keeps their people and data apart by the `id`; the `name` is the short name as it is now, which can change. Groups are told only for people who came through the organization that the app belongs to: another could have a group of the same name.

What the scopes bring is told at userinfo, where the standard puts it. An app that reads only the ID token finds it there once you turn on `profile_in_id_token` for the name and the address, or `groups_in_id_token` for groups and roles (`hallkeep app change wiki --profile-in-id-token true`). Leave them off for every other app: an ID token passes through more hands than an answer from userinfo, and some apps write it into their logs. An address says `email_verified` only when the person has shown it to be theirs, and otherwise the app is told none. When somebody signed in and the app never came to userinfo, `hallkeep explain` and the app's page name the setting as something to try.

Two uses share one core:

- **Company login** (first): the people in a company sign in once for all the services they use, over OIDC, SAML, or a check in front of services that have no login of their own. When someone leaves, one action ends their access.
- **App login** (second): a developer adds sign-up and sign-in to their own app, for customers who sign themselves up or belong to a business that does.

What it is meant to be, against the servers that exist: set up in minutes, light enough to forget about, and pleasant to administer.

What each role inside Hallkeep may do is one table, [docs/roles.md](docs/roles.md). The words used here are defined in [CONTEXT.md](CONTEXT.md), and the decisions so far are in [docs/adr](docs/adr/README.md).

## License

[Apache-2.0](LICENSE)
