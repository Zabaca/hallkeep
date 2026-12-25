# 15. The front check

**Outcome:** an app that knows nothing of single sign-on is closed to everyone but those chosen, by a proxy asking Hallkeep about each request.

**Read:** ADRs 0004, 0007; `docs/research/architecture-from-rivals.md` section 4; `docs/research/proving-it.md`.

**Owns:** `crates/front-check`; `front_check.rs` in `core`, `store`, `api` and `cli`; `crates/hallkeep/tests/parts/front_check.rs`; examples under `docs/front-check`, `.github/workflows/containers.yml`, `scripts/test-containers`; refusals R15, R16.

## Build

- One address for each proxy's way of asking: nginx `auth_request`, Caddy `forward_auth`, Traefik `forwardAuth`, Envoy `ext_authz` over HTTP. An app is found by its registered host, and never by what a visitor sent if the proxy did not say it.
- **Signing in** goes through the same authorize path as an OIDC app, and ends in a cookie on the app's own host, for that app and that host only. It is worth nothing at Hallkeep or at another app.
- **Every request** asks the decision again. Measure what that costs behind each proxy; nothing about access is cached unless the measurement says it must, and then for the lead to decide.
- **What the app receives:** headers for the person's id, name, address, groups and roles, and one signed token. The examples remove the same headers when a visitor sends them, and a setting checks that a proxy really does so.
- **No path is exempt, and every error refuses.** Two of a rival's holes were here (see the research). What must be open to everyone is left out of the check in the proxy's own configuration, where the proxy alone reads the path; the examples show how. Something that asks for JSON gets 401 and not a redirect. WebSockets work.
- A header that says which proxy may be believed is wrong by default: the operator names the proxy's address or gives it a key. The address to hold against `proxy_networks` is `ConnectedFrom`, which is with each request, and never `CameFrom`, which can be the visitor's.
- Ending a front check, a new key for its proxy and a change of `proxy_networks` count as taking something away (`FrontCheckEnded`, `ProxyKeyMade`, `FrontCheckChanged` with that field), so they go through `take_away`. The type of the signed token is there (`TokenType::FrontCheck`).

## Done when

The same set of tests runs behind the four real proxies in containers, in CI: let in, turned away, access ended between two requests, forged headers, encoded paths that proxy and app read differently, a broken cookie, Hallkeep not answering, two cookies of one name, a very long address.

## Result

Built 2026-12-24. An app that knows nothing of sign-in is closed behind nginx, Caddy, Traefik or Envoy to everyone but who may open it, and learns from headers and a signed token who it is. Migration `0011`. [docs/front-check](../front-check/README.md) is the guide, with a whole configuration for each proxy.

**For the tickets that build on it**

| Ticket | What it needs to know |
|---|---|
| 10b | Which proxy asks is held against `ConnectedFrom`. `CameFrom` is only used for counting wrong proxy keys, and a right key is never held back by that count, or a stranger could close an app |
| 11 | A front check signs in as an app of the person's (`app_sessions`), so what ends an app session closes the app too |
| 14 | `FrontChecks` in `core` has all of it. The host of a front check is added to the app's redirect addresses, and a list that takes the place of that one can drop it: whoever changes the list should be told |
| 27 | `/front-check/` is for proxies alone. A guide for Hallkeep's own proxy should not pass it on |
| Any that tells apps more | Another `Hallkeep-` header has to be in the lists of nginx and Traefik before Hallkeep sends it. Those two cannot remove headers by how their name begins |

**Checked**

| | |
|---|---|
| Behind the four proxies | 40 tests in containers with the shipped files, nine for each proxy and four for all. Among them 49 paths, 50 ways to write our headers in three forms each, 22 headers about the request, 13 hosts, 17 cookies, addresses of up to 2 MB, access and the app ended between two requests, the database away, Hallkeep away, a key that was replaced, and another organization with a front check at the same name and another port. The attacks were looked through by hand once, to see that they reach the app when someone is signed in and do not pass because all is refused |
| Against the program | 13 tests in `hallkeep/tests/front_check.rs`, and one of the command as someone types it. Each test that the review brought was broken by hand once, and failed |
| Mutants | After the review 184 on this ticket's lines: 148 caught, 36 that do not compile, none survived. Two had before, and have a test. The first run in CI was green and had not looked at `crates/front-check`, which was missing in `.cargo/mutants.toml` |
| What it costs | Asked about, one at a time: 3.7 ms with nginx and Caddy, 4.6 with Traefik, 4.4 with Envoy, where the open path takes 0.5 to 0.9. So about 3 to 4 ms for each request. With 16 at once 9.4 to 10.4 ms against 4.6 to 6.8, and 1,480 to 1,660 requests a second. The question without a proxy: 3.4 ms, and 1,590 a second. Medians of 1,000, all on one busy laptop in Docker. Another run was up to a third slower with 16 at once |

**What the review found**

An app could be opened to another organization through its own proxy. A front check is found by its host, and Caddy and Traefik pass on the host that the visitor wrote, with its port. When organization B had a front check at `wiki.example.com:8443` that was known by its network alone, the key that A's proxy showed was not looked at, and B's people got into A's app as themselves. The same went for a host that A had given up while its proxy still ran. So there is no front check without a key any more, not in the API, the command or the database. Now a second organization tries it behind each of the four proxies. With the key ignored again, that test gets into the app through Caddy.

Three smaller ones: of 50 that came back at once with one code some got a 500; an old cookie worked again once a host was changed and changed back; and a change of host did not go past a full line.

**What the proxies showed**

- *Caddy leaves out what a visitor names in `Connection`,* also the header with the person's id, and the app then sees a request of nobody. The example writes that header itself. nginx, Traefik and Envoy did not do it.
- *An open path needs the same care as the rest.* The app believes the headers there too, and Hallkeep is not asked. With nginx the app gets no header of a visitor there at all.
- *The nginx example first emptied our headers in the question.* That hid from Hallkeep what `refuse_sent_headers` is there to find. They go along now, and whoever sends one is refused.

**Decided here**

- *A proxy always shows a key* (the lead, after review). Where it asks from can narrow that, and then both have to be right. A host that no app has and a proxy that is not the app's get the same answer.
- *Another host closes the old one,* so it goes through `take_away`, and cookies from before are over, also when the app comes back to a host that it had.
- *Of many that come back at once with one code* at most one gets in. The others are told that the sign-in is over, and when they came second before the first was done, so is the first.
- *A question that can be read in two ways is refused:* a header that is missing, there twice or not in plain letters.
- *Hallkeep decides nothing by the path,* but for refusing to be asked about its own.
- *Who opens a page and may not open the app* is sent on to Hallkeep's page that says why. Everything else gets 401 or 403 as JSON.
- *The app is told through which organization someone came,* by its id in `Hallkeep-Organization` (the lead, after review). The groups of an organization that does not own the app are not told.
- *The cookie lasts a day,* for one app at one host. It is over at once when the session at Hallkeep is.
- *An address that is not verified is not told to the app.*
- *Nothing is cached.* The numbers do not ask for it.

**Changed outside this ticket's files**

- `store`: `profile` in `oidc.rs` can be used by the crate. `keys`: two kinds of token, and `Cookies::is_doubled`. `api`: three codes in `problem.rs`, and `ipnet` to read networks. `cli`: two helpers in `run.rs` for the crate, and in `problem.rs` requests that are said as commands.
- `hallkeep`: `server.rs` and `pages.rs` join the front check with the page for a sign-in that is over. `tests/command.rs` has the test of the command.
- `.cargo/mutants.toml` has `crates/front-check` in it.
- `README.md` names the guide, and `tests/browser` has the tests with the proxies, beside their files in `tests/front-check`.

**Left**

- When 11 is merged: `Hallkeep-Organization-Name`, and `"organization": {"id", "name"}` in the signed token, both from `Granted::organization()`. The configurations and the attacks have the header already.
- A WebSocket that is open stays open when access ends.
- The time after which an organization signs people out who do nothing is not counted at an app behind a front check: 15b. A day is the most.
- Whoever registers a host first keeps others from it: 15b.
- The app sees the cookie of the front check, which opens that app and nothing else.
- Not checked: HTTP/2 and HTTP/3 with the list of attacks, which is sent as HTTP/1.1 (a browser signs in over HTTP/2 where the proxy offers it), Safari and Firefox, and other versions of the proxies than those named.
