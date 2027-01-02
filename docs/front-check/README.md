# The front check

For an app that knows nothing of sign-in: a wiki, a dashboard, a tool someone made. The proxy in front of it asks Hallkeep about each request, and only who may open the app gets through. The app learns who it is from headers.

There is a whole configuration for each of these proxies. They are tested as they stand here, in the versions named, with the same list of attacks (`scripts/test-containers`):

| Proxy | Copy | Tested with |
|---|---|---|
| nginx | [nginx/wiki.conf.template](nginx/wiki.conf.template) | 1.30.9 |
| Caddy | [caddy/Caddyfile](caddy/Caddyfile) | 2.11.9 |
| Traefik | [traefik/traefik.yaml](traefik/traefik.yaml), [traefik/wiki.yaml](traefik/wiki.yaml) | 3.8.3 |
| Envoy | [envoy/envoy.yaml](envoy/envoy.yaml) | 1.40.2 |

In all of them the app is `wiki:3000`, people open it at `https://wiki.example.com`, and the proxy reaches Hallkeep at `hallkeep:8080`.

## Setting it up

1. Add the app, put the front check before it, and say who may open it:

   ```sh
   hallkeep app add wiki --public
   hallkeep front-check add wiki --host wiki.example.com    # prints the proxy's key, once
   hallkeep access grant --app wiki --group staff
   ```

2. Copy the configuration of your proxy, and change the three addresses and the certificate in it. Give the proxy its key as the variable `HALLKEEP_PROXY_KEY`, from wherever you keep secrets.
3. **Let nothing but the proxy reach the app.** The app believes the headers it gets. Whoever reaches it some other way, by its own port or from another container, is whoever they say they are. Put it in a network with the proxy alone, and publish no port of it.
4. Look at it from outside. In a private window the app has to lead to the sign-in, and this has to answer 401:

   ```sh
   curl -i -H 'Accept: application/json' -H 'Hallkeep-Person: someone' https://wiki.example.com/
   ```

If something does not work, Hallkeep's log says what about the question was wrong, by its code, such as `proxy_unknown` or `header_sent`.

## What the app gets

| Header | |
|---|---|
| `Hallkeep-Person` | The person's id, which never changes. Know people by this one |
| `Hallkeep-Name` | Their name, in UTF-8 |
| `Hallkeep-Email` | Their address, only when it is verified. It can change, and go to someone else later |
| `Hallkeep-Groups`, `Hallkeep-Roles` | The names, with commas between them |
| `Hallkeep-Organization` | The id of the organization through which they came, which never changes. It need not be the one that the app belongs to. Go by this one |
| `Hallkeep-Organization-Name` | Its short name, which can change |
| `Hallkeep-Token` | All of it signed by Hallkeep, as a JWT that is good for a minute. In it the organization is one claim: `"organization": { "id": "...", "name": "...", "title": "..." }`. The title is for people to read: show it as text, as you would any that somebody else typed, and know nobody and nothing by it |

What there is nothing to say of is left out or empty. So are the groups of someone who came through another organization than the app's own, because a group's name means something only where it was made.

Someone in many groups makes long headers, since the groups stand in `Hallkeep-Groups` and again in `Hallkeep-Token`: about 150 bytes for each group with a name of the longest kind. The configuration for nginx has room for 32 KB of them (`proxy_buffer_size`), and nginx answers 500 to whoever has more. The app has to take them too, and some take less: Node.js takes 16 KB unless it is told otherwise (`--max-http-header-size`).

An app that can check a token should go by that one alone, because no mistake in a proxy or a network can forge it. Hold it against the keys at Hallkeep's `/oauth/keys`. The `iss` has to be Hallkeep's address, `aud` the app's client id, `host` the app's host, the `typ` in its head `front-check+jwt`, and `exp` not past.

## What must not be left out

| In the configuration | Without it |
|---|---|
| Removing every `Hallkeep-` header that a visitor sends | Anyone sends `Hallkeep-Person` and is that person to the app. This is the hole that front checks are known for. Hallkeep refuses a question that still has one (`header_sent`), but it is not asked about the paths that are open to everyone. nginx removes them only on the way to the app, so with nginx whoever sends one is refused |
| The same with `_` for `-` | Many apps read `Hallkeep_Person` as `Hallkeep-Person`. nginx drops such headers by itself, unless `underscores_in_headers` is on: leave it off |
| Caddy: `request_header Connection Upgrade` | A visitor sends `Connection: Hallkeep-Person`, Caddy leaves that header out, and the app sees a request of nobody |
| Caddy: `route` around it all | Caddy sorts what is outside of it in an order of its own |
| nginx: `$server_name` in the question | With `$http_host` the visitor says which app is asked about |
| Traefik: `trustForwardHeader: false` | The visitor says which address is asked about |
| Envoy: `failure_mode_allow: false` | When Hallkeep is away, everyone gets in |
| The key | Nobody is let through. Every proxy shows one, because the host alone does not say whose proxy asks: Caddy and Traefik pass on what the visitor wrote, and that can be the host of another organization's app |

`refuse_sent_headers` is the setting by which Hallkeep refuses what a proxy ought to have removed. It is on unless you turn it off, and there is no good reason to.

If a later Hallkeep tells apps another header, add it to the lists of nginx and Traefik before the app reads it. Caddy and Envoy remove whatever begins with `hallkeep`.

## What everyone may have

No path is left out by Hallkeep. What must be open to everyone, such as a health check, is left out of the check in the proxy, because only the proxy knows which path it goes by. Each configuration has `/healthz` as an example. Delete it if you need none.

Name whole paths, one by one. With a beginning (`/public/`) or a pattern, `/public/..%2fadmin` is open to the proxy and `/admin` to the app. Where the configuration writes the path to the app itself, leave it so.

## The key, and where the proxy asks from

Each app has a key of its own for its proxy, and a proxy that does not show it is refused. You can also say from where it has to ask, and then both have to be right:

```sh
hallkeep front-check change wiki --network 192.0.2.7
```

Hallkeep holds the network against the address that connects to it, and never against a header.

A new key ends the one before at once, and the app is closed until the proxy has the new one: `hallkeep front-check new-key wiki`.

Proxies need `/front-check/` and nobody else does. On the proxy in front of Hallkeep's own address, do not pass it on.

## Another host, and the end

With another host, `hallkeep front-check change wiki --host docs.example.com`, the old one is closed at once, and everyone signs in anew. That is so too when the app comes back to a host that it had before.

To take an app off Hallkeep, do it in this order:

1. Stop the app's site in the proxy, or put the app's own sign-in before it. Look at it from outside.
2. Only then `hallkeep front-check end wiki`.

The other way round nobody gets in either, because the proxy is refused. But a proxy that goes on asking for an app that is not there leads to a hurried change, and the change that brings the site back quickest is to take out the check, which opens the app to everyone. A host whose front check has ended can also be registered by someone else. Their front check has another key, so your proxy lets none of their people in.

## When someone else has the host

A host has one front check in the whole installation, and whoever comes first has it. `host_taken` does not say who that is. If the host is yours, ask whoever runs this Hallkeep. On its server they see whose it is, and take it from them for you:

```sh
hallkeep free-host wiki.example.com    # says who has it, and changes nothing
hallkeep free-host wiki.example.com --from southwind --for northwind-dental
```

The other app is closed at that moment, and the key of its proxy opens nothing. That organization finds it in its audit log, without your name. The host is kept for yours until your front check is there, for seven days at most. Whoever else asks for it is told `host_taken`, as before. When the seven days are over and nobody came, Hallkeep's log says so (`kept_host_unused`), and anyone can take it.

`--for-anyone` in place of `--for` keeps it for nobody. Then the organization that lost it can take it straight back. A host that is kept for the wrong organization is given on in the same way, with that one after `--from`.

## What it costs

Each request asks Hallkeep, which reads from its database whether the person may still open the app, and signs a token. Nothing is kept from one request to the next, so whoever loses access is out at the next one.

Measured through each proxy with everything on one busy laptop in Docker, 1,000 requests each. "Open" is the same app on a path that is not asked about:

| | One at a time, open | Asked about | 16 at a time, open | Asked about | Asked about, a second |
|---|---|---|---|---|---|
| nginx | 0.7 ms | 3.7 ms | 4.6 ms | 10.0 ms | 1,566 |
| Caddy | 0.5 ms | 3.7 ms | 5.3 ms | 9.4 ms | 1,656 |
| Traefik | 0.9 ms | 4.6 ms | 6.0 ms | 10.4 ms | 1,482 |
| Envoy | 0.9 ms | 4.4 ms | 6.8 ms | 9.5 ms | 1,642 |

Times are medians. Since they were taken, each request also reads how long the person was away. That is made up for by two questions less to the database, so it costs nothing more.

A page with 50 pictures asks 51 times. Pictures and styles that are no secret can come from another host that has no front check.

## While Hallkeep is updated

This is for whoever runs Hallkeep with several copies, and only for the update that brings `free-host`. While copies of the version before still run beside new ones:

- **Someone who signs in to an app behind a front check gets 400 at an older copy.** Where people come back to is no longer in the list that those read. Whoever is signed in to the app goes on. So stop the older copies soon, or all of them first, which closes the apps until a new one is there.
- **An older copy lets people on however long they were away,** and what they do there is not noted. A new one can then ask them to sign in earlier than it had to.
- **What an older copy writes into an app's list of redirect addresses for a front check is ignored.** Nothing has to be put right afterwards.

## Good to know

- **When Hallkeep or its database is away, the app is closed.**
- **A request with very long cookies is refused.** Hallkeep takes 32 KB of address and headers together. Behind Caddy, Traefik and Envoy a browser that sends more gets status 431 with no words from Hallkeep, and shows a page of its own. nginx refuses earlier, with 400: a header of more than 8 KB, unless `large_client_header_buffers` gives more. Clearing the cookies of the site helps.
- **A WebSocket is asked about when it opens.** One that is open stays so when access ends, until either side closes it. Have the app or the proxy close them after a time, if that matters.
- **Someone who is signed in to the app signs in again after a day at the latest.** When they sign out of Hallkeep, or their session there ends, or they lose access, the app is closed at the next request. With access given back they sign in anew.
- **Whoever is away for longer than the organization's rules allow signs in again** (`idle_minutes`), at the app as at Hallkeep. Each request that is let through counts as a sign of the person, for the organization through which they came. Someone who belongs to several and works all morning in the app of one can have to sign in again for another whose rules are stricter. It is noted about once a minute, so it can be up to a minute early.
- **A page that asks by itself keeps its person signed in,** such as a dashboard that loads anew every minute in a tab that nobody looks at. That cannot be told from someone at work. `longest_hours` ends such a session all the same. If that matters, set it to a working day.
- **Each app needs a host of its own.** Browsers do not tell ports apart for cookies, nor paths. Whoever answers on another port of that name gets the app's cookie from whoever goes there, and can open the app as them.
- **The app sees the cookie of the front check.** It opens that app and nothing else, not even Hallkeep.
- **A program with no browser** cannot sign in here. It gets 401 and what to do about it, as JSON.
- **Where people come back to after signing in** (`https://wiki.example.com/_hallkeep/back`) belongs to the front check. It is shown beside the app's redirect addresses and is not in that list, so whatever you do with the list, the front check goes on.
