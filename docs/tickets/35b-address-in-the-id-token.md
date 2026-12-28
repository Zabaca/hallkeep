# 35b. An app can get the address in its ID token

**Outcome:** an app that reads who somebody is only from the ID token works, by one setting of that app.

**Why:** 35a found it. The Cloudflare dashboard reads the address from the ID token alone. Google Workspace, Tailscale and 1Password do not say where they read it. Hallkeep puts it there only when the app asks by the parameter `claims`.

**After:** 17, since both touch the app's settings everywhere. Migration 0031.

## Decided

- **One setting for each app, off at first,** beside `groups_in_id_token` and made like it: API, configuration files, command line, plans, and the console under Advanced. It puts in what the granted scopes `email` and `profile` allow, and nothing that was not asked for by its scope.
- **Off is right for most:** an ID token goes through the browser's hands in some apps and lands in logs, and userinfo gives the same.
- **`email_verified` says the truth** as userinfo says it. An address that nobody has shown to be theirs is never called verified.
- **A test sign-in says it.** When an app takes the code and the token and never asks userinfo, the explainer names this setting as what to try. It does not say that this is the fault, since it cannot know.
- **No `preferred_username`.** Hallkeep has no user names. One made from the address would be the same for two people at two domains, and an app that goes by it would let one in as the other. The templates name the app's own setting for it. **One exception, decided 2026-12-27 for ticket 36:** an app that is moved in from authentik was told a name there, and knows people by it. Without it everybody gets a second app account. That name is not made up here: it was theirs in that app already, and nobody else had it. So it goes only to an app that was told it there, only of those who came with it, each once in the organization and never given to anybody else, also after they left, and nobody changes it here. So nobody can get in as another by it, which is what the rule above is for.
- **No scheme without a dot for 1Password** in this ticket. Any program on a device can claim such a scheme.

## Done when

- An app with the setting on and `openid email` gets the address in the ID token; without the scope it does not; with the setting off it does not. Each has a test that turns red when its line is broken by hand.
- The OpenID suite's plans stay green, with the setting off and on.
- The templates that need it set it, and the Cloudflare dashboard becomes `ready`.

## Result

**Built.** The setting is `profile_in_id_token`, and not "address", because the scope `profile` brings the name by it too. It stands wherever `groups_in_id_token` does.

- *One rule for both settings:* `claims::with_scopes` puts into the ID token what a scope brings that the app was given. What is said of each claim comes from `claims::tell`, for the ID token and for userinfo, so `email_verified` cannot differ. For somebody who has not shown the address to be theirs neither place has an address.
- *Whether the app asked userinfo* was known nowhere. It is noted of each sign-in once (`app_sessions.asked_userinfo`), before the decision, which stays the last thing that is read. When that fails the app gets its answer all the same. The trigger `one_way` lets a sign-in change only by its end; 0031 lets this one note through too, from false to true and never back. Null says that nobody looked: a sign-in from before, or one that an earlier version made while a new one was put in its place.
- *The explainer's note* `userinfo_not_asked` comes when the app is the organization's own, has its tokens, asked for `profile` or `email`, never came to userinfo, and has the setting off. It names no fault. The console says it in its own words, under "It works." after a try.
- *Risk:* turning the setting on or off waits for nobody, as with the groups, since the app can read the same at userinfo. In a plan, turning it off counts as taking something away.

**Templates.** The Cloudflare dashboard sets it and is `ready`: its own page says that it reads the ID token. Google Workspace, Tailscale and 1Password set it too, though their pages, read again on 2026-12-27, do not say where they read the address. With it on, either way works. 1Password stays `no`, for its scheme without a dot. No template was tried at the real service.

**Judged.** The OpenID suite's Basic plan runs twice, with the setting off and on. On, two modules that otherwise pass end with a warning, `oidcc-scope-email` and `oidcc-alternate-happy-flow`: the suite did not ask for the address in the ID token by name. It says itself that the standard allows it.

**Taken out by hand,** each red: the scope not looked at, the setting always on, the setting without effect, `email_verified` always true, userinfo not noted, the setting not saved.

**Left**

- A sign-in that is refreshed keeps what counted when it began, as with the groups. After the setting is turned on, people sign in to the app once more.
