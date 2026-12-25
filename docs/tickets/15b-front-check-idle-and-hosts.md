# 15b. The front check keeps an organization's idle limit, and a host belongs to who has it

**Outcome:** someone whom the organization's rules would send to sign in again is not let into an app behind a front check, and nobody can keep an organization from guarding its own host.

**Needs:** 15, 10b, 14.

**Read:** ADR 0007 (what it says of being away), the Result of 15, `store/src/sessions.rs`.

**Owns:** `crates/front-check`; `front_check.rs` in `core`, `store`, `api` and `cli`; `docs/front-check`; ADR 0007 as far as it speaks of this.

## Build

- **The idle limit.** With `idle_minutes: 15` and five hours away, Hallkeep sends the browser to sign in, and the app answers 200 (shown in the review of 15). ADR 0007 says that being away cannot be told at an app, but here every request is seen. Count it, without a write for each request: noting that someone is there once a minute is enough, and it skips a row that is held (05b). A person at work in such an app counts as there at Hallkeep too, or say in the ADR why not. The strictest limit among the organizations whose rules hold for the app decides.
- **Whose host.** Whoever registers a host first keeps it, so organization B can keep A from guarding its own name (`host_taken`). Choose the simplest thing that is safe: the operator frees a host by command, and the error says so without saying who has it. Proof by a DNS record comes with 45, if a customer needs it.

- **An app's redirect addresses and its front check.** Whoever replaces the list of redirect addresses can drop the front check's own address, and then nobody can sign in at that app, without a word (14 and 15 both saw it). The front check's address is not in that list for people to keep: it belongs to the front check, stays as long as that does, and is shown beside the list.

## Done when

The five hours from above end in a sign-in and not in the app, over two copies of the program. A thousand requests of one person in a minute cost one write. The operator takes a host from one organization and the other registers it, and the old one's key opens nothing.
