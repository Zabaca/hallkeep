// Forgejo, by templates/apps/forgejo.json. scripts/try-app forgejo runs it.

import { tryForge } from "./forge.ts";

tryForge({
  program: "forgejo",
  newSource: "/admin/auths/new",
  groupFields: [
    "Claim name providing group names for this source. (Optional)",
    "Group claim value for administrator users. (Optional - requires claim name above)",
  ],
  lastAdmin: "error page",
  fill: async (page, settings) => {
    // The type of the source comes first, and shows the fields of its kind.
    await page.locator("#auth_type").locator("..").click();
    await page.getByRole("option", { name: "OAuth2" }).click();
    await page.getByLabel("Authentication name").fill(settings["Authentication name"]!);
    await page.locator("#oauth2_provider").locator("..").click();
    await page.getByRole("option", { name: settings["OAuth2 provider"]! }).click();
    for (const field of ["Client ID (Key)", "Client Secret", "OpenID Connect Auto Discovery URL", "Additional scopes"]) {
      await page.getByLabel(field).fill(settings[field]!);
    }
    await page.getByRole("button", { name: /Add authentication source/i }).click();
  },
});
