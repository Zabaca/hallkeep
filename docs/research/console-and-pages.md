# The interface: what people struggle with and praise

> Research from 2026-12-23, kept as it was reported. It is evidence, not a decision: the decisions are in [docs/adr](../adr/README.md). Versions and prices were true on that date.

Console UX research for Hallkeep: beating authentik is the low bar; Pocket ID v3 is the real one, and it has no SAML that I found.

CONCLUSIONS
1. authentik's core problem is that one job (add an app) is spread over several kinds of object. Make the app the only object; its connection and access are parts of it.
2. New apps should let nobody in until someone is chosen. authentik defaults to everyone.
3. SAML belongs in the first release: 11 of the 14 commercial apps below document only SAML.
4. Pocket ID v3 (10 Dec 2026) already has plain words, one-form setup and extras hidden until wanted. The openings left are SAML, a test sign-in, errors that carry their fix, and offboarding that reports what remains.
5. Password hashes and passkeys can probably be carried from authentik, but only from its database.

1. WHAT PEOPLE STRUGGLE WITH
authentik (specific faults: strong, from its issues, docs and source; "the interface is poor" in general: moderate, few voices; no Reddit threads came up in search)
- "I needed to configure like 3 three separate things to create a new 'Application', I still don't understand why" https://news.ycombinator.com/item?id=41601038 (2024). A combined wizard exists now, but still asks for provider type, authorization flow and bindings: https://github.com/goauthentik/authentik/blob/main/website/docs/add-secure-apps/applications/manage_apps.mdx
- Required flow fields sit empty in a collapsed section, then "only a generic error message": https://github.com/goauthentik/authentik/issues/27017
- An error naming the wrong cause; the true one is only in the network response (16 reactions): https://github.com/goauthentik/authentik/issues/13714
- The invitation guide shipped a flow without the invitation stage (28 reactions): https://github.com/goauthentik/authentik/issues/9719
- Delegated admins see sections they cannot use: https://github.com/goauthentik/authentik/issues/16644
- Saving a form silently wiped a value set by API: https://github.com/goauthentik/authentik/issues/22744. This bears on ADR 0005: a form must show or preserve every field the API holds.
- Counter-evidence: "as a beginner i didnt have difficulty" (35 upvotes) https://hub.utsukta.org/item/f58bd032-9a5a-4d61-bae5-42bd02ba15f5
Keycloak (thin and old): "the UI is incredibly confusing" https://news.ycombinator.com/item?id=23087599 (2020).
Okta (weak): one comment, that its policy screens make passkey-only sign-in "next to impossible" https://news.ycombinator.com/item?id=49757574

2. WHAT IS PRAISED, AND THE PATTERN
- Pocket ID: "Uncluttered and straight and to the point" https://lemmy.world/comment/15787272. Pattern: one form, then one page with the values to copy; eight extras off until enabled. https://github.com/pocket-id/website/blob/main/src/content/docs/docs/blog/pocket-id-v3.mdx
- Tailscale: "a lot more confidence that I've set up the access rules as I need them", said against Cloudflare's admin https://news.ycombinator.com/item?id=31839032. Pattern: the rule and its effect are visible.
- Cloudflare Access: no praise found, but worth copying: test a rule against all existing people before and after a change. https://developers.cloudflare.com/changelog/post/2025-04-21-access-bulk-policy-tester/
- WorkOS: a walk-through per login server, ending in a "Test sign-in" button. https://workos.com/docs/admin-portal
- Tinyauth: one container, then one label per app. https://tinyauth.app/docs/getting-started/
- Clerk: no usable evidence on its console.

3. STEP COUNTS (numbered actions in each product's docs; approximate)
| Job | authentik | Pocket ID | Zitadel | Okta | Hallkeep target |
|---|---|---|---|---|---|
| OIDC app | 6, everyone gets in | 4, plus 3 for access; nobody by default | about 5, inside a project | about 9, everyone by default | 3: pick app, type its address, choose who. Then copy 3 values and test |
| SAML app | 5; from metadata it creates only the provider | none found | 4, inside a project | 10 | 3: pick app, paste its metadata address, choose who. Then copy ours and test |
| Add a person | 5, then a separate way in | 6, incl. login code | about 4, can email an invitation | 5 | 1 form: email, groups, send. Always show the link too, for when mail is not set up |
| Remove a person | 2 to deactivate, 2 to delete | 1 menu action | not found | 3 to deactivate, then delete | 1 action and a confirmation listing what will happen, then the report |
"Honest" means the page also says what must be done inside the app, and which plan it needs.
- authentik's recovery link or email first needs a recovery flow configured on the brand.
- Its scheduled offboarding is Enterprise and in preview.
- Pocket ID's SCIM deletes app accounts it did not create on first sync. Ours should match by email and preview first: https://github.com/pocket-id/website/blob/main/src/content/docs/docs/configuration/scim.mdx

4. FAILED SIGN-INS (the two message columns are my design judgment)
| Case | The person sees | The admin sees |
|---|---|---|
| Redirect address mismatch | "This app sent an address we don't recognize. Nothing is wrong with your account." Address sent, reference number | Sent and allowed side by side, difference marked. Offer "add" only if the host is already the app's |
| Clock skew | "The app's clock and ours disagree", reference | Both times, the gap, which side to fix |
| Wrong audience | Usually the app's own error, not ours | What we issued and for whom; the test sign-in catches it |
| No access | "You're signed in as X, but don't have access to Y." Ask an admin, or switch person | Person, app, the missing grant, a "give access" button |
- On a bad redirect address the server must not redirect, and should tell the person: RFC 6749 4.1.2.1, https://www.rfc-editor.org/rfc/rfc6749#section-4.1.2.1
- Never show the person the allowed addresses, group or rule names, or whether an email exists. authentik shows the policy reason only to superusers or a debug flag; copy that split.
- In OIDC the app checks audience and most clock errors, so we often record a success. The audit log should say "issued", not "signed in to the app".

5. TEMPLATES
- authentik: well over 200 prose guides, each repeating console steps. Of 25 I opened, 5 are marked authentik-supported and 20 community.
- Okta: 8,000+ entries, built by vendors or customers; its team reviews and tests each: https://developer.okta.com/docs/guides/submit-app-overview/
- Pocket ID, the one to copy: over 100 community guides with the settings as data on top. The build writes the console steps and fails on bad data: https://github.com/pocket-id/website/blob/main/src/content/docs/docs/helping-out/documentation.md
Proposal: one data file per app in our repo, read by both console and docs.
- Fields: name, icon, connection, address patterns with {host}, claims or attributes, our value to their field name, link to their settings page, plan needed, SCIM (yes, no, plan), docs link, last checked (date, version, by whom).
- CI checks the shape and dead links. The console shows "last checked". Start with these 25, plus "any OIDC app" and "any SAML app".

6. MOVING FROM AUTHENTIK (read from source and docs, not tried)
- API gives people, groups, apps, bindings, redirect addresses, and client secrets if the caller may change the provider: https://github.com/goauthentik/authentik/blob/main/authentik/core/api/utils.py
- The blueprint export leaves out write-only fields, naming the OAuth secret, and hardcodes keys. Use the API: https://github.com/goauthentik/authentik/blob/main/website/docs/customize/blueprints/export.mdx
- Password hashes: I found no API read. The database holds them in Django's format, which we could verify, then rehash at next sign-in.
- Passkeys: the database holds the public key and the domain, which is the hostname. Same hostname: should carry. New hostname: enroll again.
- Not portable: flows, stages, expression policies. List them for the admin.
- Two traps. An authentik app with no bindings is open to everyone, so import that as an explicit grant and flag it. Apps that key accounts on the subject id will duplicate people unless we keep each app's old value.

THE 25 APPS (my selection; I could not get Okta's 2026 ranking)
Source unless linked: authentik's guides, https://github.com/goauthentik/authentik/tree/main/website/integrations. "Not checked" means just that.
| App | Takes | Plan | SCIM |
|---|---|---|---|
| Google Workspace | SAML, OIDC (https://knowledge.workspace.google.com/admin/apps/setting-up-sso) | unverified | none found; has its own directory API |
| Microsoft 365 | SAML, WS-Federation | unverified | Entra P1 plus paid add-on (https://learn.microsoft.com/entra/identity/app-provisioning/enable-scim-api) |
| Slack | SAML | Business+ or Enterprise (https://slack.com/help/articles/203772216-SAML-single-sign-on) | same plans |
| GitHub | SAML | Enterprise Cloud | yes |
| Atlassian | SAML | Guard Standard | yes, Guard Standard |
| Notion | SAML | Business or Enterprise | Enterprise |
| Zoom | SAML | Business and up, vanity URL | Business and up |
| Figma | SAML | Organization or Enterprise | same plans |
| Linear | SAML | Enterprise | Enterprise |
| HubSpot | SAML | Professional or Enterprise | same plans (https://blog.hubspot.com/sales/crm-sso) |
| 1Password | OIDC | Business | yes, through a bridge you run |
| AWS IAM Identity Center | SAML | unverified | yes |
| Cloudflare dashboard | SAML | all plans (https://developers.cloudflare.com/fundamentals/manage-members/dashboard-sso/) | Enterprise, and only from Okta, Entra or authentik |
| Tailscale | OIDC | unverified | all paid plans (https://tailscale.com/pricing) |
| Nextcloud | OIDC, SAML | free | not checked |
| Immich | OIDC | free | not checked |
| Jellyfin | neither built in; LDAP plugin | free | not checked |
| Grafana | OIDC | free | not checked |
| GitLab self-managed | OIDC, SAML | tier for sign-in not checked | Premium or Ultimate, needs SAML |
| Gitea / Forgejo | OIDC | free | not checked |
| Vaultwarden | OIDC | free | not checked |
| Paperless-ngx | OIDC | free | not checked |
| Proxmox VE | OIDC | free | not checked |
| Portainer | OIDC | free; group sync needs Business Edition | not checked |
| Home Assistant | OIDC through a community add-on | free | not checked |
"Free" for self-hosted apps is from general knowledge, not checked today.

GAPS: I worked from docs and source, not from running the products or viewing screenshots.
