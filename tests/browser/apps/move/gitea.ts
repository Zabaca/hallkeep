// Gitea goes by the id that it is told, for each source of its own. Here authentik tells it the name to sign in with.

import type { Browser } from "@playwright/test";
import { forge } from "./forge.ts";

export default (browser: Browser) => forge(browser, "gitea", { sources: "/-/admin/auths", known: "user_username" });
