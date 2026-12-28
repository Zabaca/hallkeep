# 41. Open sign-up, and keeping fakes out

**Outcome:** someone new to an app makes themselves in under a minute, and a script that makes ten thousand gets tired first.

**Read:** ADRs 0002, 0007, 0008; results of 12 and 13.

**Owns:** its modules in `signin`, `store`, `api`, `console`; refusals R12, R13, R25 as far as sign-up goes.

## Build

- **Off until an app switches it on.** Who signs up becomes a member of an organization the app names for it, or makes one (42). What is asked: address and a way to sign in; more only if the app says so.
- **An address counts once it is proven** by a code. Until then nothing is reserved, and nothing is kept for longer than a day.
- **An address that is known already** gets the same page and the same time; the mail it receives says that they are here already and how to sign in.
- **Against fakes:** limits by network and by address's domain, throwaway domains by a list that ships with the program and can be added to, a small sum the browser has to work out (with a way through without script), and a place to plug in a captcha of the operator's choice, off by default. Every refusal tells a real person what to do.
- An organization can ask that new people wait for a yes, or allow only certain domains.
- Mail cannot be used to flood a stranger: limits by receiver.
- Terms and privacy addresses of the app are shown, and what was agreed to and when is kept.

## Done when

Browser tests at 360 px. A script with 200 addresses behind it is slowed as the ticket says while a person on the same network still gets in. 500 timed tries do not tell a known address from a new one.

## 41a. The sum and the list alone, ahead of 40 (2026-12-27)

`crates/sign-up`, which nothing uses yet, with no page, table, route or setting. **Owns:** that folder, `scripts/throwaway-domains`, `tests/browser/sum.spec.ts`, its line in `crates/hallkeep/tests/dependencies.rs`, refusal R46.

## Result of 41a

**The sum hardly holds up a patient script.** It costs ten thousand sign-ups a few cents on rented processors and less than a tenth of a cent on a rented graphics card, and a script with many networks sends the form as if it had no script. It stops programs that fill in whatever form they find, and it makes each try cost the sender more than it costs us. **What does hold a patient script up,** and has to be there in 41 without the sum being counted on:

1. a letter with a code, to an address that it can read, before anything is kept;
2. limits by network and by the address's domain, since a domain of one's own costs a few dollars and has any number of addresses;
3. waiting for a yes, or only certain domains, where an organization wants that;
4. a captcha of the operator's choice, for whoever is attacked all the same.

**What it costs**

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

Each browser's row is 21 sums by the script that ships, from the first touch of the form. It is worked out while somebody types, so with an address of twenty letters even the slowest row is mostly over when they press the button. The page stood still for 0.2 s at most with a tenth of a core, and for 0.3 s in the translated one.

Ten thousand sums are 25,000 million rounds: half an hour of one core, some 2 to 5 cents at 4 cents an hour for a core (assumed) that is up to twice as slow as this Mac's. On the graphics card it is 3 seconds, at the 46 cents an hour that such a card cost in the middle of 17 offers in December 2026, or 0.04 cents.

**No phone was measured.** What stands for one is calculated: a Cortex-A53, which most cheap phones from 2015 to 2020 have, takes 2.4 cycles a byte with instructions for SHA-256 and 15.5 without (OpenSSL's own table), which at 1.4 GHz makes some 4 and 0.7 million rounds a second.

**A larger sum does not help.** Ten times as much is a minute for the old phone, and half a cent for the script. Work that needs memory narrows the gap by four to five times, and is cents all the same: the card does 7,100 scrypt a second with 16 MiB each (published), Chromium on this Mac 40, in a library written in JavaScript. For that every page would carry the library, a phone would need the memory, and a sum would cost the server 27 ms to make instead of 0.4. Argon2 needs WebAssembly, which our policy for scripts forbids.

**Decided here**

- **A number to find, not zeros to hit.** The server draws one of 1,000 numbers and works out PBKDF2 of it (5,000 rounds); the browser tries them in turn. So the longest is twice the usual. With zeros to hit, one in fifty waits four times as long.
- **PBKDF2, since browsers have it built in.** No cryptography is sent to the browser (ADR 0004), and the policy for scripts stays as it is.
- **What the server has to know is sealed and goes along** (`Purpose::Sum` in `keys`): until when, which network, the answer. It keeps nothing until a sum is spent. The answer is the half of the result that the browser was not shown.
- **Five minutes, one app, one network** (an IPv4 address, or a /64 of IPv6, as with tries). The script asks for one at the first touch of the form, so looking at the page costs nothing, and for another when it is nearly over.
- **Without script** there is a button that is there until the script hides it, and that comes back when the script cannot do its work. Five at once and six a day from each network (`WITHOUT`).
- **The list** is that of `disposable-email-domains` on GitHub, 12,730 domains at 5eb01f8 of 2026-12-26, in the public domain (CC0 1.0), which PyPI uses too. People look after it and ask for a picture of the service with each new domain. The larger lists are gathered by machines. `scripts/throwaway-domains` takes a newer one and says what came and went. It adds 190 KB to the program and no memory of its own.
- Apple's, Firefox's, DuckDuckGo's and others' addresses that pass letters on are not on it, and a test holds that at each update.
- **The operator's own lines** come over it: `bad.example` adds one, `!good.example` takes one out, `!*` leaves out all that ship. The nearest domain counts.

**Checked with:** the tests of R46, `sum.spec.ts`, and every mutant of the crate, which are all caught but one that only makes the search slower.

**What 41 has to do**

| | |
|---|---|
| Spending | `Spends` by one statement on a unique column, forgotten after `until`. Without it a sum is good for five minutes for anybody on that network |
| Counting | Sign-ups that are `Sent::Nothing` by network against `WITHOUT`. When it is used up: allow scripts, come back in four hours, or ask to be invited. Asking for a sum is counted too |
| The page | What `sum.js` looks for stands at its top. `crates/sign-up/examples/page.rs` is a whole one. The script stands right after the form, or the button for those without it is seen for a moment. After a `Fault` the form comes back with what was typed |
| The list | Asked before the address is looked up. Its refusal says that letters to that address reach nobody for long, and to give one that they keep |
| Setting | One for the operator's lines, read with `Throwaway::with` when the program starts. Its faults name the line |
| Updating | Somebody runs `scripts/throwaway-domains` before a release |

**Not checked**

- A phone, and Safari on one. WebKit and Firefox on this Mac passed `sum.spec.ts` by keyboard, by hand; CI runs it in Chromium. The WebKit that Playwright has here does nothing when any button is clicked, on the plainest page too.
- That a page which the browser kept whole and shows again works out another sum: browsers under test load it anew.
- How many real people have an address at a domain on the list.
