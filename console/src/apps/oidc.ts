import type { Answer } from "../api/client.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

type Connected = Pick<AppInFull, "oidc" | "settings">;
type ByOidc = { [name in keyof Connected]: NonNullable<Connected[name]> };

/** One that signs people in with OpenID Connect, by itself or behind a front check. */
export type OidcApp = AppInFull & ByOidc;

export const usesOidc = <App extends Connected>(app: App): app is App & ByOidc =>
  app.oidc !== null && app.settings !== null;
