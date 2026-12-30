// Forgejo goes by the id that it is told, for each source of its own. Here authentik tells it the UUID it has.

import type { Browser } from "@playwright/test";
import { forge } from "./forge.ts";

export default (browser: Browser) => forge(browser, "forgejo", { sources: "/admin/auths", known: "user_uuid" });
