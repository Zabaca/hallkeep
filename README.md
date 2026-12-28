# Hallkeep

An open source login server for companies and for the apps they build, written in Rust.

**Status: not ready to use.** What works so far: you set it up, make a passkey, sign in and sign out. You can invite people, add apps and say who may open them, from the command or with the API, and people sign in to the apps with OpenID Connect. Signing out of Hallkeep also ends the sign-ins to apps that were begun from there, unless an app is set to outlast it, and tells each app that wants to know.

This page is how to begin. The others are in [docs](docs), and all of it is at https://github.com/Zabaca/hallkeep:

- [an app and its sign-in, with Grafana](examples/grafana/README.md), and [apps that have none of their own](docs/front-check/README.md)
- [the setup of an organization in a file](docs/configuration-files/README.md)
- [agents, and what waits for a person](docs/approval/README.md), and [Hallkeep for an AI model](docs/mcp/README.md)
- [what each role may do](docs/roles.md), and [the words used here](CONTEXT.md)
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

**Connections to Postgres.** One copy of Hallkeep opens up to 20, or what `HALLKEEP_DATABASE_CONNECTIONS` says (8 at least). Two fifths are kept for people who sign in. A fifth each is for changes, for what the API reads and for finding out who calls it, so changes and lists, however many, keep nobody from signing in, and no organization has more than half of what the API reads with. Postgres allows 100 in all unless it is set up otherwise, and a small hosted one often far fewer: `SHOW max_connections` tells. Take what it allows, leave out ten for yourself, for commands and for backups, and what other programs use, and divide the rest by the number of copies. Count one copy more, because the old and the new one run side by side during an update. So with 100 and three copies, 20 each is good; with 30 and one copy, give 10.

**Apps in a private network.** Hallkeep tells an app that someone signed out at the address that was given for it, if one was. Admins write those addresses, so it reaches public ones only. If apps of yours are in a private network, name that network: `HALLKEEP_OUTGOING_NETWORKS=10.20.0.0/16`, with commas between several. Whoever may add an app can then have Hallkeep send such a message to anything in there, so name no more than you need. The same setting lets an organization name a mail server of its own in there, which is reached only at port 25, 465, 587 or 2525. The mail server of your own settings can be anywhere without it. Programs that people let in as agents have a setting of their own, `HALLKEEP_PROGRAM_NETWORKS` ([docs/mcp](docs/mcp/README.md)). A proxy for outgoing requests is not used. When an app cannot be told, Hallkeep goes on trying for a day, and `hallkeep audit` says which app it is, what is wrong and since when, from the second try in a row that failed. Its own log says so from the first.

**Mail.** Hallkeep sends invitations through a mail server that you name with `HALLKEEP_MAIL_HOST` and `HALLKEEP_MAIL_SENDER`, and mostly `HALLKEEP_MAIL_LOGIN` and `HALLKEEP_MAIL_PASSWORD`, or `HALLKEEP_MAIL_PASSWORD_FILE`. It insists on TLS, from the first moment on (port 465). `HALLKEEP_MAIL_SECURITY=starttls` is for port 587, and `none` sends letters open, for a server on the same machine or network. A certificate authority that you add to the machine counts once Hallkeep has started again. `hallkeep test-mail you@example.com`, with the same settings, sends a letter and says in plain words what is wrong when it does not go. Without a mail server nothing is missing but the letters: whoever invites somebody gets the link to pass on.

With Docker, put the same settings in a file called `.env` beside `compose.yaml`, one on each line, such as `HALLKEEP_MAIL_HOST=smtp.example.com`, and type `docker compose up` again. `docker compose exec hallkeep hallkeep test-mail you@example.com` then tries them.

Codes to sign in and recovery links go out once a second, 20 at a time from each copy of Hallkeep, whether anybody has the address or not: otherwise somebody could hear from when their own letter comes whether another address is known here. So a letter waits up to a second, and when 5,000 people ask at the same moment the last one waits a little under five minutes with one copy. They go in turn: one from each network that asks, or from each person who is signed in, and a network that had its turn goes behind all that did not. So a flood holds up others by one letter for each network that it comes from, however many it asks for: with 40 networks a new code comes two to three seconds later, with 3,000 almost three minutes. For these turns an IPv6 network is a /48, so a flood from a neighbour in the same /48 does hold you up. A letter that failed has a place of its own when it is tried again: two of the 20 are for those, so mail servers that turn a first try away on purpose do not keep a code from anybody while a flood goes on. In our test, with a flood from 60 networks, it came after 15 seconds. A mail server that says nothing for a minute holds up a new code by up to about 45 seconds.

`HALLKEEP_LETTERS_AT_ONCE` (50) is how many letters each copy has on their way at once, and so how many connections your mail server sees from it. A fifth is for invitations and letters to admins, which wait for each other there. The rest is for codes and recovery links, and half of that goes out each second, all in the same moment. When your mail server takes longer than two seconds for a letter it can see up to twice as many. Set it to no more than your mail server allows, divided by the number of copies. If it allows 10 and you run one copy, set 10: four codes or links go out each second, and other letters two at a time. A server that is asked for more turns some away, mostly with 421. Those letters are tried again and none is lost, but they come later. Hallkeep then lets no more go at once than the server took, says so in the log, and tries more again after minutes, and ever more rarely when that fails. Each copy finds that out for itself and knows nothing of the others. So with several copies the setting still matters: one that takes the other's connections has a letter turned away now and then, and somebody who listens closely could learn from it whether an address is known here. Letters through a mail server that an organization named itself do not count.

An organization can have 500 open invitations. It sends at most 200 letters a day through your mail server, or as many as `HALLKEEP_MAIL_LETTERS_A_DAY` says, and 5 of those to one address. A recovery that an admin starts for somebody counts as one of the 5. When a mail server is given a letter and does not say whether it took it, the letter may have arrived: it is sent twice more at most, two and six hours later, and each time counts. Links that are passed on by hand have no limit but that of open invitations. Neither do letters through an organization's own mail server, if it gave Hallkeep a login for that. Without a login they count like yours: that server could be your own, under another name.

**Whose an address is.** Apps are told only an address that is known to be the person's. A letter from your mail server shows it, when somebody new joins by its link. A link that was passed on by hand shows nothing, nor does one that went through a mail server that an organization named itself, because its admins may read what goes through there. In both cases the person can show it with a code by mail, on the page of their apps or the one about how they sign in, when Hallkeep has a mail server of its own. You can say it yourself too, on the machine that Hallkeep runs on: `hallkeep vouch robin@example.com` says who has that address and where it comes from, and with `--yes` it is theirs. Look at both first: an admin can invite any address and accept the link themselves, and can show any address of their people. Whoever reads the mail that comes there will be able to sign in as that person. It counts in every organization, so no admin can vouch, and the audit log of each says that you did. An address that only an organization shows, and the person never gave, can be vouched for when they belong to no other organization. `--take-back` undoes it, and signs them out everywhere.

A letter shows who reads the mail that comes there, and not whose address it is: an admin can invite a mailbox of their own and pass the link on. So whoever joins another organization is shown all that lets somebody in as them, but for what they have just signed in with: other passkeys, a password, a second step, other addresses. They tick what is theirs. The rest stops working, everywhere, and they are told so before. On their other devices they sign in again whatever they ticked, because what somebody got in with as them can be gone by then. An address that somebody did not tick can be shown to be theirs again by a code. Without a mail server that takes your word: `hallkeep vouch` says that they gave it up and when, so ask them and nobody else before you say `--yes`.

A mailbox can be somebody else's later, such as reception@example.com. So whoever belongs to no organization any more is not let back in by a mailbox alone. When their address is invited again, the page asks: sign in as they did before, or join as somebody new, whom your apps do not know from before. Whoever is new takes the address over. `hallkeep vouch` moves it in the same way, and says first whose it was. Somebody who is disabled keeps their address.

Apps are told the name that the organization shows of somebody, and the address that it shows once that is known to be theirs. Until then they are told no address, also when the person has shown another one to be theirs, and the page of their apps says so. When an admin changes the address, apps see none until the new one is known to be theirs. Vouch for your own after setup, for apps that let nobody in without an address.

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
