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

/**
 * Of two, the one that was made later is the new one, also after all apps were turned back to the other: the id
 * of a key begins with when it was made.
 */
export const newOf = (login: Login): Key | undefined =>
  login.keys.reduce<Key | undefined>(
    (last, key) => (last === undefined || key.id > last.id ? key : last),
    undefined,
  );
export const oldOf = (login: Login): Key | undefined =>
  login.keys.find((key) => key.id !== newOf(login)?.id);

/** Whether apps are given the old one, though there is a new one. Those that stay are on the new one then. */
export const isTurnedBack = (login: Login): boolean =>
  login.keys.length > 1 && activeOf(login)?.id === oldOf(login)?.id;

/** How far it is with going over to a new one. */
export type Stage =
  | "none"
  | "one"
  /** A new one is there and no app is answered with it. */
  | "made"
  /** Some apps are answered with each. */
  | "changing"
  /** The old one is there, and no app is answered with it. */
  | "changed";

export const stageOf = (login: Login): Stage => {
  if (activeOf(login) === undefined) return "none";
  if (oldOf(login) === undefined) return "one";
  if (login.apps_staying.length > 0) return "changing";
  return isTurnedBack(login) ? "made" : "changed";
};

/** Those that use SAML, by title, and whether each is answered with the old one while there is a new one. */
export const usersOf = (apps: readonly App[], login: Login): { app: App; isOld: boolean }[] => {
  const staying = new Set(login.apps_staying.map((one) => one.id));
  const back = isTurnedBack(login);
  return apps
    .filter((app) => app.saml !== null)
    .map((app) => ({ app, isOld: staying.has(app.id) !== back }))
    .sort((one, other) => one.app.title.localeCompare(other.app.title));
};

const DAY = 24 * 60 * 60 * 1_000;
/** A change that somebody began and left so long ago is told on Home. */
const LEFT_AFTER = 7 * DAY;
/** As long before its end as the API says it of the one that signs. */
const ENDS_SOON = 60 * DAY;

export type Owed =
  | { what: "closed"; apps: number }
  /** `apps` where only those are answered with it, and `over` once it has ended. */
  | { what: "ends"; at: string; over: boolean; apps: number | undefined }
  /** How many are answered with the old one, where that is known from here. */
  | { what: "left"; apps: number | undefined };

/** What is to be done about it, the worst first. */
export const owedOf = (login: Login, now = Date.now()): Owed | undefined => {
  const [active, beside] = [activeOf(login), besideOf(login)];
  if (active === undefined) return undefined;
  const staying = login.apps_staying.length;
  if (active.certificate === null) return { what: "closed", apps: 0 };
  if (staying > 0 && beside?.certificate === null) return { what: "closed", apps: staying };
  // Each that an app is answered with, the first to end before the other.
  const used = [
    { at: active.certificate.ends_at, apps: undefined },
    ...(staying > 0 && beside?.certificate != null
      ? [{ at: beside.certificate.ends_at, apps: staying }]
      : []),
  ].sort((one, other) => Date.parse(one.at) - Date.parse(other.at));
  const [first] = used;
  if (first !== undefined && Date.parse(first.at) - now <= ENDS_SOON) {
    return { what: "ends", ...first, over: Date.parse(first.at) <= now };
  }
  if (staying === 0 || now - Date.parse(active.since) <= LEFT_AFTER) return undefined;
  return { what: "left", apps: isTurnedBack(login) ? undefined : staying };
};

const signWith = (api: Api, key: Key, body: { apps_stay?: boolean; app?: string }) =>
  api.post("/saml/keys/{saml_key}/sign", { saml_key: key.id }, body);

/**
 * Makes a new one and begins with it, every app staying with the one that it has. Where it stopped halfway,
 * somebody else made one meanwhile, or all were turned back, it goes on from there: there is never a third.
 */
export const begin = async (api: Api) => {
  let got = await api.get("/saml", {});
  if (besideOf(got.value) === undefined) got = await api.post("/saml/keys", {}, undefined);
  const next = newOf(got.value);
  return next !== undefined && isTurnedBack(got.value)
    ? signWith(api, next, { apps_stay: true })
    : got;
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
