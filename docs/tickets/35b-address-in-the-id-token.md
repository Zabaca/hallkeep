# 35b. An app can get the address in its ID token

**Outcome:** an app that reads who somebody is only from the ID token works, by one setting of that app.

**Why:** 35a found it. The Cloudflare dashboard reads the address from the ID token alone. Google Workspace, Tailscale and 1Password do not say where they read it. Hallkeep puts it there only when the app asks by the parameter `claims`.

**After:** 17, since both touch the app's settings everywhere. Migration 0030.

## Decided

- **One setting for each app, off at first,** beside `groups_in_id_token` and made like it: API, configuration files, command line, plans, and the console under Advanced. It puts in what the granted scopes `email` and `profile` allow, and nothing that was not asked for by its scope.
- **Off is right for most:** an ID token goes through the browser's hands in some apps and lands in logs, and userinfo gives the same.
- **`email_verified` says the truth** as userinfo says it. An address that nobody has shown to be theirs is never called verified.
- **A test sign-in says it.** When an app takes the code and the token and never asks userinfo, the explainer names this setting as what to try. It does not say that this is the fault, since it cannot know.
- **No `preferred_username`.** Hallkeep has no user names. One made from the address would be the same for two people at two domains, and an app that goes by it would let one in as the other. The templates name the app's own setting for it.
- **No scheme without a dot for 1Password** in this ticket. Any program on a device can claim such a scheme.

## Done when

- An app with the setting on and `openid email` gets the address in the ID token; without the scope it does not; with the setting off it does not. Each has a test that turns red when its line is broken by hand.
- The OpenID suite's plans stay green, with the setting off and on.
- The templates that need it set it, and the Cloudflare dashboard becomes `ready`.
