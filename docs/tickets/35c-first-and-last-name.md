# 35c. A first and a last name

**Outcome:** an app that wants a first and a last name gets the right ones, and an admin hears before anybody signs in that some are missing.

**Why:** Slack, Notion, Figma, Linear, Zoom and Atlassian take them (35a). Hallkeep keeps one name, and nobody can split "Ana María de la Cruz" or "Nguyễn Văn An" by a rule.

**After:** 32e, before the rest of 35. Migration 0036.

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
