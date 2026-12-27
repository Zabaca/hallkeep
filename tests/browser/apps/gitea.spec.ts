// Gitea, by templates/apps/gitea.json. scripts/try-app gitea runs it.

import { tryForge } from "./forge.ts";

tryForge({
  program: "gitea",
  newSource: "/-/admin/auths/new",
  groupFields: ["Claim name providing group names", "Group Claim value for administrator users"],
  lastAdmin: "quiet",
  fill: async (page, settings) => {
    // The type of the source comes first, and shows the fields of its kind.
    await page.locator("#auth_type").locator("..").click();
    await page.getByRole("option", { name: "OAuth2" }).click();
    await page.getByLabel("Authentication Name").fill(settings["Authentication Name"]!);
    await page.locator("#oauth2_provider").locator("..").click();
    await page.getByRole("option", { name: settings["OAuth2 Provider"]! }).click();
    for (const field of ["Client ID (Key)", "Client Secret", "OpenID Connect Auto Discovery URL", "Additional Scopes"]) {
      await page.getByLabel(field).fill(settings[field]!);
    }
    await page.getByRole("button", { name: "Add Authentication Source" }).click();
  },
});
