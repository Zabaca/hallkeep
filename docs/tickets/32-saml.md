# 32. Signing in to apps by SAML

**Outcome:** the apps that companies pay for and that take only SAML let people in through Hallkeep.

**Read:** ADRs 0004, 0009 (its list of duties is part of this ticket); `docs/research/saml-library.md`.

**Owns:** `crates/saml`, its modules in `store`, `api` and `console`; new rows in `docs/refusals.md`.

## 32a, ahead of 31

The crate alone, since it needs nothing of the others: reading a request, making and signing an answer, our metadata, reading the app's metadata, every duty of ADR 0009, with its fuzzing and `xmlsec1` in CI. No database, no pages, no route: what the rest has to give it is an argument. 31 then finds a crate that works, and this ticket goes on with storing, pages and whole sign-ins.

## Build

- **Signing in** started by the app (redirect and POST) and started from my apps, through `decide_access` like every other way. The answer goes only to a registered address, never to the one in the request unless it is that one.
- **Our metadata** and certificate for each organization, at an address and as a file. Changing the certificate: the next is shown first, both can be told to the app, and nobody is warned after the fact: Home says so 60 days before one ends.
- **What the app gets:** name id (address, a permanent id, or one kept from elsewhere), attributes by the names the app wants, groups. The usual settings suit GitHub, Slack and Google as their pages say; the rest is under Advanced.
- **Everything ADR 0009 lists:** 64 KiB, length of the ID, odd characters, `NotBefore`, Slack's qualifiers, no empty signature, a signed request without a certificate, errors of our own.
- **The app's metadata** is read for four things only (its id, its addresses, its certificate, whether it signs), pasted or fetched by the client of 31, shown before it is saved. DOCTYPE refused, size limited.
- Not in this version: single logout, encrypted answers.
- **Refused, each with a test:** an unregistered address, another organization's app, an old or repeated request, a request altered after signing, a name that breaks out of its element, somebody without access.
- Explaining and trying a sign-in (18) work for SAML too.

## Done when

The checks ADR 0009 asks for run in CI, and each is seen to fail on an altered answer. Whole sign-ins with SimpleSAMLphp, mod_auth_mellon and a self-hosted GitLab pass in the weekly run and once now. Property tests over names in many scripts read back what went in.
