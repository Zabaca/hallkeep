# 35c. A first and a last name

**Outcome:** an app that wants a first and a last name gets the right ones, and an admin hears before anybody signs in that some are missing.

**Why:** Slack, Notion, Figma, Linear, Zoom and Atlassian take them (35a). Hallkeep keeps one name, and nobody can split "Ana María de la Cruz" or "Nguyễn Văn An" by a rule.

**After:** 32c, before the rest of 35. Migration 0036.

**Owns:** the two fields in `people.rs` of `store`, `api` and `cli`, in `config`, in `claims.rs` of `oidc`, and on the pages where a person or an admin changes a name.

## Decided

- **Two fields that may be empty,** on the membership beside the name. The name stays what Hallkeep shows. The same letters are refused as in a name.
- **Filled in by the person, an admin, a file or an import.** Nothing is ever split from the name, also not as a proposal on the form.
- **OpenID Connect:** `given_name` and `family_name`, by the scope `profile` and only when they are there. Never an empty text.
- **SAML:** two more sources for an attribute. An empty one is left out.
- **An app can need them** (`required` in its template). Its page then says how many of those who have access lack one, with their names and the place to fill it in, and so does the answer when somebody is given access. Whoever lacks one is still let in: the app decides what it does then.
- **Who changed what** is in the log, like a change of the name.
- An invitation asks for neither. Whoever joins finds the two fields beside their name, and may leave them empty.

## Done when

- Someone with both, one or none signs in by OpenID Connect and by SAML, and the app reads exactly what is there.
- A file, the command and the API set, show and clear both. An import takes them when it has them.
- The app's page names who lacks one, before anybody signed in.
- The attributes in the six templates are no longer marked as missing.

## Result

Built on 2026-12-27, migration 0036.

- **Where the two are.** `given_name` and `family_name` on the membership, both nullable, held to the rule of a name by the database. An app is told those of the organization that the person came through, chosen where the name is chosen. `given_name` and `family_name` go by the scope `profile`, only when there.
- **Who writes them.** The person when they join (all three join pages; where they have to sign in again first, on the page after), an admin on the person's page, the API (`PATCH` on a person; `""` or `null` takes one away), `hallkeep person change --given-name --family-name`, and a file (`[people."address"]`, by address or id). The export has them.
- **An app that needs them** is set by `needs_full_name`: API, `--needs-full-name`, file, and a tick in its settings. Its page, `hallkeep app show` and the answer to giving access say how many of this organization's people who were given access lack one, and name the first 20.

**Decided**

- A template sets `needs_full_name` when the app is added (35), from what it marks `required`. No template marks a name attribute as missing, so no template changed. That nothing linked an app to its template is closed (0069): see below.
- "Have access" is given directly or through a group, with the membership not ended, whether or not the app is on. Lacking either name counts.
- A change of the two is a change of the person as a change of their name is: version, who and when, and the log. No agent needs a yes for it that it would not need for the name.
- A file sets only what it says: a person or a field that is left out stays. It is told as set by the file when changed by hand.
- Joining again after leaving clears the old two and takes what is typed.

- **Added after the merge** (`names-lacking`): where who lacks one cannot be looked up, the API (`lacking_names_not_looked_up`), the app's page, `hallkeep app show` and `access grant` say that, since no list would read as nobody. The tool `give_access` now says who lacks one, or that it could not be looked up; before it said neither.

**Left**

- SAML: the two sources are there (`GivenName`, `FamilyName`), and an answer has them since 32d-2 (`hallkeep` `saml::an_app_reads_the_first_and_the_last_name_that_are_there`, `saml::no_app_reads_what_somebody_is_called_at_another_organization`).
- A front check is not told them.
- The API does not warn that a file sets something else of a person, since no file does.
- Whoever signs in here already and joins another organization may give the two there, though the name is not asked on that page.

**Measured:** the console's kit is 143.9 KB of 150, unchanged. Who lacks a name, with 20,000 people who have access: about 110 ms in a debug build, also before Postgres has counted the tables. Asked as one statement it took over a second there and was cut off, so the program puts the two lists together.

## An app keeps its template's name (0069)

An app that is added from a template keeps the template's name, however it is added: by the API, `hallkeep app add`, the agents' tool, the console or a file. The API gives it as `template`, and `hallkeep app show` says it. An app that was written out has none, and so has every app that was there before.

**It is told and never decides.** No check, no access and no setting of a connection hangs on it. A template that changes later changes no app, and one that is taken away leaves its name behind, so whoever reads it has to be ready for a name that no template has.

**An export says it in a comment** and sets no `template`: a file that names a template needs its blanks, which are not kept, and lets the template fill in what is left out, where an export writes every setting. So a file means the same when it is applied, and an app that such a file makes elsewhere has no template's name. A file that names a template for an app that is there gives it none.
