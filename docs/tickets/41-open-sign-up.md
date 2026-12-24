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
