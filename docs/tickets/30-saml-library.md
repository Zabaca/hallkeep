# 30. Which SAML library

**Outcome:** a decision, tested by running it, on what makes and reads our SAML messages. No SAML goes into the product here.

**Read:** ADR 0004; `docs/research/libraries.md` (SAML part); `docs/research/proving-it.md` section 2.

**Owns:** `docs/adr/0009-*.md`, `docs/research/saml-library.md`, `crates/hallkeep/tests` is not touched. The trial's code is thrown away; keep it in a folder outside the repository.

## Find out by doing

1. With `samael` at its newest release, `default-features = false`, build a signed response and a signed assertion as we would send them (RS256, exclusive canonicalization, our attributes with odd characters: accents, `&`, `<`, line breaks, an emoji, a comment-like string, very long values). Check each with `xmlsec1` from a pinned container, and with `python3-saml` and `SimpleSAMLphp` or `mod_auth_mellon` as strict receivers.
2. The same with the fallback, `xmlsec1` in a process of its own, far enough to know what it costs: image size, time for each signature, how it fails, how the key reaches it without touching a disk or a command line.
3. Read a request sent by the redirect binding: size limits before and after decompression, DOCTYPE and entities, a signature over the query string. Say what `samael` does with hostile input (the vectors named in the research, a decompression bomb, nested elements), and whether a panic is possible.
4. State of the project: who maintains it, how old the new engine is, how its tests compare with `xmlsec`'s, open issues, what it brings in (`cargo deny`, `rsa` advisories, unsafe code), and what FerrisKey and the other Rust servers use now.
5. Which attributes and signatures GitHub Enterprise Cloud, Slack and Google Workspace ask for in their published documents: signed response, signed assertion or both; NameID formats; required attributes. A table with links.

## Decide

Write ADR 0009. Weigh that for company login we only **make** signatures, over documents we built ourselves, and check none that come from outside in the first version. Say what would make us change the choice, and what CI must check for good.

## Done when

The ADR has the numbers and the results of the strict receivers, the research file has the commands to repeat them, and the pull request holds only those two documents and the table row in `docs/adr/README.md`.
