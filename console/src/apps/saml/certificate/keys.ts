import type { Answer, Api } from "../../../api/client.ts";

export type Login = Answer<"get", "/saml">;
export type Key = Login["keys"][number];
export type App = Answer<"get", "/apps">["items"][number];

/*
 * An organization has one key that signs, and at most one beside it: the next one, which has signed nothing yet,
 * or the one from before. To everybody but whoever runs Hallkeep a key is its certificate.
 */

export const activeOf = (login: Login): Key | undefined =>
  login.keys.find((key) => key.state === "active");
export const besideOf = (login: Login): Key | undefined =>
  login.keys.find((key) => key.state !== "active");

/** How far it is with going over to a new one. */
export type Stage =
  | "none"
  | "one"
  /** A new one is there and nothing uses it. */
  | "made"
  /** New apps get the new one, and some that were there still have the one from before. */
  | "changing"
  /** The one from before is there, and no app is answered with it. */
  | "changed";

export const stageOf = (login: Login): Stage => {
  if (activeOf(login) === undefined) return "none";
  const beside = besideOf(login);
  if (beside === undefined) return "one";
  if (beside.state === "next") return "made";
  return login.apps_staying.length > 0 ? "changing" : "changed";
};

/** Those that use SAML, by title, and whether each is answered with the certificate from before. */
export const usersOf = (apps: readonly App[], login: Login): { app: App; stays: boolean }[] => {
  const staying = new Set(login.apps_staying.map((one) => one.id));
  return apps
    .filter((app) => app.saml !== null)
    .map((app) => ({ app, stays: staying.has(app.id) }))
    .sort((one, other) => one.app.title.localeCompare(other.app.title));
};

/** A change that somebody began and left so long ago is told on Home. */
const LEFT_AFTER = 7 * 24 * 60 * 60 * 1_000;

export type Owed =
  { what: "closed"; apps: number } | { what: "ends"; at: string } | { what: "left"; apps: number };

/** What is to be done about it, the worst first. */
export const owedOf = (login: Login, now = Date.now()): Owed | undefined => {
  const active = activeOf(login);
  if (active === undefined) return undefined;
  const staying = login.apps_staying.length;
  if (active.certificate === null) return { what: "closed", apps: 0 };
  if (staying > 0 && besideOf(login)?.certificate === null)
    return { what: "closed", apps: staying };
  if (login.notes.some((note) => note.code === "saml_certificate_ends")) {
    return { what: "ends", at: active.certificate.ends_at };
  }
  const isLeft = staying > 0 && now - Date.parse(active.since) > LEFT_AFTER;
  return isLeft ? { what: "left", apps: staying } : undefined;
};

const signWith = (api: Api, key: Key, body: { apps_stay?: boolean; app?: string }) =>
  api.post("/saml/keys/{saml_key}/sign", { saml_key: key.id }, body);

/**
 * Makes a new one and begins with it, every app staying with the one that it has. Where it stopped halfway, or
 * somebody else made one meanwhile, it goes on from there: there is never a third.
 */
export const begin = async (api: Api) => {
  let got = await api.get("/saml", {});
  if (besideOf(got.value) === undefined) got = await api.post("/saml/keys", {}, undefined);
  const next = besideOf(got.value);
  return next?.state === "next" ? signWith(api, next, { apps_stay: true }) : got;
};

/** One app is answered with this one from now on. */
export const goOver = (api: Api, key: Key, app: string) => signWith(api, key, { app });

export const end = (api: Api, key: Key) =>
  api.remove("/saml/keys/{saml_key}", { saml_key: key.id });

/** Every app goes over to another one than this at once, and this one ends. Pressed again, it goes on where it stopped. */
export const leaveAtOnce = async (api: Api, old: Key) => {
  let got = await api.get("/saml", {});
  if (!got.value.keys.some((key) => key.id === old.id)) return got;
  if (activeOf(got.value)?.id === old.id) {
    if (besideOf(got.value) === undefined) got = await api.post("/saml/keys", {}, undefined);
    const other = besideOf(got.value);
    if (other !== undefined) await signWith(api, other, {});
  } else {
    const other = activeOf(got.value);
    if (other !== undefined && got.value.apps_staying.length > 0) await signWith(api, other, {});
  }
  return end(api, old);
};
