import type { Answer } from "../api/client.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

/** One that signs people in with OpenID Connect, by itself or behind a front check. */
export type OidcApp = AppInFull & {
  oidc: NonNullable<AppInFull["oidc"]>;
  settings: NonNullable<AppInFull["settings"]>;
};

export const usesOidc = (app: AppInFull): app is OidcApp =>
  app.oidc !== null && app.settings !== null;
