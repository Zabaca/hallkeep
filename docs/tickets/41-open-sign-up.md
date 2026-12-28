# 41. Open sign-up, and keeping fakes out

**Outcome:** someone new to an app makes themselves in under a minute, and a script that makes ten thousand gets tired first.

**Read:** ADRs 0002, 0007, 0008; results of 12 and 13.

**Owns:** its modules in `signin`, `store`, `api`, `console`; refusals R12, R13, R25 as far as sign-up goes.

## Build

- **Off until an app switches it on.** Who signs up becomes a member of an organization the app names for it, or makes one (42). What is asked: address and a way to sign in; more only if the app says so.
- **An address counts once it is proven** by a code. Until then nothing is reserved, and nothing is kept for longer than a day.
- **An address that is known already** gets the same page and the same time; the mail it receives says that they are here already and how to sign in.
- **Against fakes:** limits by network and by address's domain, throwaway domains by a list that ships with the program, off until the operator turns it on, and can be added to, and a place to plug in a captcha of the operator's choice, off by default. Every refusal tells a real person what to do.
- An organization can ask that new people wait for a yes, or allow only certain domains.
- Mail cannot be used to flood a stranger: limits by receiver.
- Terms and privacy addresses of the app are shown, and what was agreed to and when is kept.
- **An address with an open invitation there:** whoever signs up to a customer with it is led to that invitation and does not join beside it. Otherwise a customer can end up without an owner: the invited first owner signs up before opening the letter and is a plain member, the invitation then says that they belong there already, and an app's key invites no owner. Test: the first owner signs up first, and is the owner in the end.
- **Letters of all customers together:** the limit counts for each organization, so whoever makes ten customers has ten times the letters. A limit for each person who makes them, or for each app, has to stand above it.
- **An app's own server makes customers by itself** only after a person has said so once for that app: a switch on the app, off until then, that a person turns on, or an agent whose request a person says yes to. Whichever of 41 and 42 builds the route builds the switch. Until then no key makes a customer without a yes.

## Done when

Browser tests at 360 px. A script with 200 addresses behind it is slowed as the ticket says while a person on the same network still gets in. 500 timed tries do not tell a known address from a new one.

## 41a. The list alone, ahead of 40 (2026-12-27)

`crates/sign-up`, which nothing uses yet, with no page, table, route or setting. **Owns:** that folder, `scripts/throwaway-domains`, its line in `crates/hallkeep/tests/dependencies.rs`, refusal R46. It was to have a sum for the browser as well, which was built, measured and left out.

## Result of 41a

**There is no sum in the browser, and none is to be built** (decided 2026-12-27). It costs a script a few cents for ten thousand sign-ups, and nothing when it says that it has no script and comes from many networks. It would cost whoever has an old phone some six seconds, and Hallkeep a script and a refusal to keep. What holds a script up, and what 41 is built on:

1. a letter with a code, to an address that it can read, before anything is kept;
2. limits by network and by the address's domain, since a domain of one's own costs a few dollars and has any number of addresses;
3. waiting for a yes, or only certain domains, where an organization wants that;
4. a place for a captcha of the operator's choice, for whoever is attacked all the same.

Should somebody ask for a sum one day: commit 740e97aa has the last one, whole, with its script, tests in a browser and what 41 would have had to do.

**What the sum cost.** The server drew one of 1,000 numbers and worked out PBKDF2 of it with 5,000 rounds, which browsers have built in, and the browser tried the numbers in turn.

| Who | Measured | A sum in the middle | At most |
|---|---|---|---|
| Server, to make one | 2,600 a second on one core | 0.4 ms | |
| Server, to check one | 1.1 million a second on one core | 0.001 ms | |
| Browser on this Mac (M3 Ultra, Chromium in a container) | 11 million rounds a second | 0.3 s | 0.4 s |
| The same with 0.3 of a core, about an old phone with instructions for SHA-256 | 3.1 million | 1.0 s | 1.6 s |
| The same with 0.1 of a core | 1.0 million | 2.5 s | 5.3 s |
| Chromium for another kind of processor, translated, with 0.3 of a core: about an old phone without those instructions | 0.7 million | 5.8 s | 8.4 s |
| Script, on one core of this Mac | 13 million | 5 a second | |
| Script, on all 28 cores while other work ran | 220 million | 88 a second | |
| Script, on one graphics card (RTX 4090) | 8,857 million, as others published it | 3,500 a second | |

Each browser's row is 21 sums. Ten thousand sums are 25,000 million rounds: half an hour of one core, some 2 to 5 cents at 4 cents an hour for a core (assumed) that is up to twice as slow as this Mac's. On the graphics card it is 3 seconds, at the 46 cents an hour that such a card cost in the middle of 17 offers in December 2026, or 0.04 cents.

**No phone was measured.** What stands for one is calculated: a Cortex-A53, which most cheap phones from 2015 to 2020 have, takes 2.4 cycles a byte with instructions for SHA-256 and 15.5 without (OpenSSL's own table), which at 1.4 GHz makes some 4 and 0.7 million rounds a second.

**A larger or another sum does not help.** Ten times as much is a minute for the old phone, and half a cent for the script. Work that needs memory narrows the gap by four to five times, and is cents all the same: the card does 7,100 scrypt a second with 16 MiB each (published), Chromium on this Mac 40, in a library written in JavaScript. For that every page would carry the library, a phone would need the memory, and a sum would cost the server 27 ms to make. Argon2 needs WebAssembly, which our policy for scripts forbids.

**The list**

- It is that of `disposable-email-domains` on GitHub, 12,730 domains at 5eb01f8 of 2026-12-26, in the public domain (CC0 1.0), which PyPI uses too. People look after it and ask for a picture of the service with each new domain. The larger lists are gathered by machines. It adds 190 KB to the program and no memory of its own.
- **Upkeep:** `scripts/throwaway-domains` takes a newer one, or the one at a commit that is named, and says what came and what went. It stops when one in twenty is gone. Somebody runs it before a release.
- Apple's, Firefox's, DuckDuckGo's and others' addresses that pass letters on are not on it, nor are the large mail services, and a test holds that at each update.
- **It is off until the operator turns it on** (decided 2026-12-27). A line `*` takes in the list that ships, `bad.example` adds a domain, also without the list, and `!good.example` takes one out. The nearest domain counts, so a line says something of all below it too.
- It stops whoever does not think about it. A domain of one's own is on no list.

**Checked with:** the tests of R46, and every mutant of the crate, which are all caught but one that only makes the search slower.

**What 41 has to do**

| | |
|---|---|
| Asking | Before the address is looked up. The refusal says that letters to that address reach nobody for long, and to give one that they keep |
| Setting | One for the operator's lines, read with `Throwaway::with` when the program starts. Without it nobody is turned away for their domain (`Throwaway::default`). Its faults name the line |

**Not checked:** how many real people have an address at a domain on the list.
