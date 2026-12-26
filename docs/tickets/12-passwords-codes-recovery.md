# 12. Passwords with a second step, codes by email, recovery

**Outcome:** someone who cannot use a passkey can still sign in safely, and someone who lost everything can get back without an admin being able to become them.

**Read:** ADRs 0002, 0007, 0008; `docs/research/console-and-pages.md`; `docs/design.md`; NIST SP 800-63B-4 for passwords.

**Owns:** in `signin`: `means.rs`, `sign_in.rs`, `recover.rs`, `home.rs`, `steps.rs`, `passkeys.rs`, `pages.rs` and their templates; `means.rs` and `signin.rs` in `core` and `store`; in `keys`: `passwords.rs`, `second_step.rs`; `crates/hallkeep/src/jobs/recovery.rs`, `tests/passkeys.rs`, `tests/pages.rs`; refusals R8, R10, R13, R24, R25 as far as passwords and codes go. A code that verifies an address (`email_codes`, purpose `verify`) is written here with the other codes.

## Build

- **Passwords:** argon2id, at least 12 characters, no rules on which characters, refused when on a list of common ones that ships with the program. Hashes from elsewhere (authentik's PBKDF2, bcrypt) can be checked and are replaced at the next sign-in, since ticket 36 brings them. Hashing runs apart from the web threads, with a limit on how many at once.
- **Second step:** an app's six digits (TOTP), each accepted once; ten recovery codes, each good once, shown once; a passkey counts for both steps. The state between the steps belongs to one browser and one person.
- **Codes by email** to a verified address, as a sign-in method an organization can allow: six digits, ten minutes, five tries, one use, tied to the browser that asked.
- **Recovery:** always to the person's own verified address, or a recovery code. An admin can start one and never sees the link. It is said on the page and by mail that a recovery happened. Whether old passkeys go on working is asked, not assumed.
- **A person's own means:** list, name and remove passkeys; set or remove a password; set up the second step. Each takes a `FullySignedIn`, fresh. The last way in cannot be removed.
- **Where a stricter organization wants more than someone has,** the page offers to set up exactly that, before the app opens. Today they are only sent to sign in again. It holds both ways: a password where a passkey is asked for, and the reverse (`decide_fully_signed_in` refuses both today).
- **Nobody learns who exists:** same answer, same work, same time, for a person nobody knows. Mail is sent after the answer.
- **The jobs of a recovery** (from 11; `core/src/jobs.rs`). What goes to the same place is one line, and a silence there has the whole line wait. A line is named by the app, else the organization, else the person, else the job's own key. So queue a recovery with `Whose::Person`, or with `Whose::Nobody` and a key of its own for an address that nobody has, and never with an organization: then what fails for one person holds up no other. Do not put the address in the key. In `jobs/recovery.rs` say `NotDone::refusal` only when the mail server's no is about this recipient or this letter: a 5xx to `RCPT TO` or to what follows `DATA`. All before that is `NotDone::silence`, whatever the number: no connection, a TLS connection that fails, a 5xx as greeting, a password of ours that it does not take (535), a sender that it does not take, and every 4xx. Those are our settings or its trouble, and a refusal would give up letters that nothing is wrong with. A refusal is tried again about a minute, an hour, six hours and a day later and then given up. Make sure that a code or link that has run out by then is not sent. While a mail server is away each recovery finds that out by itself; at most 8 of a copy's 32 places go to lines that failed.

## Done when

Browser tests go through each path, wrong turns included. A timing test over 200 tries cannot tell a known address from an unknown one. An organization that asks for two steps gets two, whichever way someone came in.
