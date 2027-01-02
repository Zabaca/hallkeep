import type { Answer, Api, Got } from "../../../api/client.ts";
import { ProblemError, toProblem } from "../../../lib/problem.ts";
import { words } from "./Certificate.words.ts";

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

/** One that does not open signs nothing, and its certificate is shown to nobody. */
export const opens = (key: Key): boolean => key.certificate !== null;

/** Whether it is past its end: then no app can go over to it. */
export const isOver = (key: Key, now = Date.now()): boolean =>
  key.certificate !== null && Date.parse(key.certificate.ends_at) <= now;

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

/** The apps that are answered with this key: nobody gets in to them when it does not open, or once it is ended. */
export const answeredWith = (apps: readonly App[], login: Login, key: Key): App[] => {
  const isOld = oldOf(login)?.id === key.id;
  return usersOf(apps, login)
    .filter((one) => one.isOld === isOld)
    .map((one) => one.app);
};

/**
 * How it is with the certificates, all of it from one reading. What the page says, shows and offers is chosen from this
 * and from nothing else: the same key can be the one that signs, be shut or have no app in many ways.
 */
export interface State {
  login: Login;
  stage: Stage;
  active: Key | undefined;
  /** Of two, the one that was made later. Alone, it is this one. */
  next: Key | undefined;
  old: Key | undefined;
  users: ReturnType<typeof usersOf>;
  all: App[];
  onOld: App[];
  onNew: App[];
  /** What does not open: none, one or both. */
  shut: Key[];
  /** The one of two that opens while the other does not. */
  left: Key | undefined;
  /** The apps that are answered with what does not open, and the others. */
  stop: App[];
  rest: App[];
  /** No app can go over to `left`, since it is past its end: then that one has to go too. */
  leftIsOver: boolean;
  /** And some apps stay with it, so nothing can be changed as long as they are there. */
  isStuck: boolean;
  /** To which apps went over from the other one. Nobody knows which of them have it, and one that does not lets nobody in. */
  lacking: Key[];
}

export const stateOf = (login: Login, apps: readonly App[], now = Date.now()): State => {
  const [active, next, old] = [activeOf(login), newOf(login), oldOf(login)];
  const users = usersOf(apps, login);
  const on = (isOld: boolean) => users.filter((one) => one.isOld === isOld).map((one) => one.app);
  const [onOld, onNew] = [on(true), on(false)];
  const all = users.map((one) => one.app);
  const shut = login.keys.filter((key) => !opens(key));
  const left = shut.length === 1 ? login.keys.find(opens) : undefined;
  const isOldLeft = left !== undefined && left.id === old?.id;
  const leftIsOver = left !== undefined && left.id !== active?.id && isOver(left, now);
  const rest = left === undefined ? [] : isOldLeft ? onOld : onNew;
  const lacking: Key[] = [];
  if (next !== undefined && old !== undefined) {
    if (opens(next) && onNew.length > 0) lacking.push(next);
    // They were on the new one before, or some of them: as long as that one signed nothing it is `next`.
    const isBack = isTurnedBack(login) && next.state === "former";
    if (opens(old) && onOld.length > 0 && isBack) lacking.push(old);
  }
  return {
    login,
    stage: stageOf(login),
    active,
    next,
    old,
    users,
    all,
    onOld,
    onNew,
    shut,
    left,
    stop: shut.length === 0 ? [] : left === undefined ? all : isOldLeft ? onNew : onOld,
    rest,
    leftIsOver,
    isStuck: leftIsOver && rest.length > 0,
    lacking,
  };
};

/** Whether there is one alone, which the page then shows. */
export const isBelow = ({ stage, shut }: State): boolean => stage === "one" && shut.length === 0;

/** Of these, by title, those that are still there: one can be removed while the others go over. */
export const stillThere = ({ all }: State, those: readonly App[]): string[] =>
  those.filter((app) => all.some((one) => one.id === app.id)).map((app) => app.title);

/** Whether the app ever was answered with the old one. One that was added since the new one began never was. */
export const hadOld = (app: App, login: Login, changed: ReadonlySet<string>): boolean => {
  const active = activeOf(login);
  if (active === undefined || isTurnedBack(login) || changed.has(app.id)) return true;
  return Date.parse(app.created_at) <= Date.parse(active.since);
};

const DAY = 24 * 60 * 60 * 1_000;
/** A change that somebody began and left so long ago is told on Home. */
const LEFT_AFTER = 7 * DAY;
/** As long before its end as the API says it of the one that signs. */
const ENDS_SOON = 60 * DAY;

export type Owed =
  | { what: "closed"; apps: number }
  /** The one that signs does not open, and the apps that stay with the other get in. */
  | { what: "one closed" }
  /** `apps` where only those are answered with it, and `over` once it has ended. */
  | { what: "ends"; at: string; over: boolean; apps: number | undefined }
  /** How many are answered with the old one, where that is known from here. */
  | { what: "left"; apps: number | undefined };

/** What is to be done about it, the worst first. */
export const owedOf = (login: Login, now = Date.now()): Owed | undefined => {
  const [active, beside] = [activeOf(login), besideOf(login)];
  if (active === undefined) return undefined;
  const staying = login.apps_staying.length;
  if (active.certificate === null) {
    return staying > 0 && beside?.certificate != null
      ? { what: "one closed" }
      : { what: "closed", apps: 0 };
  }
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

/** What whoever pressed had read: each app that uses SAML, and those of them that let nobody in after it. */
export interface Told {
  all: readonly App[];
  stop: readonly App[];
}

/** Each app that uses SAML, as it is now and not as the page has it. */
const appsNow = async (api: Api): Promise<App[]> => {
  const all: App[] = [];
  let after: string | null = null;
  do {
    const query: { limit: number; after?: string } = { limit: 200 };
    if (after !== null) query.after = after;
    const { value } = await api.get("/apps", {}, query);
    all.push(...value.items);
    after = value.next;
  } while (after !== null);
  return all.filter((app) => app.saml !== null);
};

const appsChanged = () => new ProblemError({ code: "saml_apps_changed", ...words.appsChanged });

/** Nothing is done to an app that whoever pressed was not told of: somebody can have added or changed one since. */
const holdTo = async (api: Api, login: Login, ends: readonly Key[], told: Told): Promise<void> => {
  const apps = await appsNow(api);
  const isIn = (those: readonly App[]) => (app: App) => those.some((one) => one.id === app.id);
  const stop = ends.flatMap((key) => answeredWith(apps, login, key));
  if (apps.every(isIn(told.all)) && stop.every(isIn(told.stop))) return;
  throw appsChanged();
};

const otherShut = () => new ProblemError({ code: "saml_key_closed", ...words.otherShut });

/**
 * Each app that whoever pressed was told of goes over, one by one. One that was added just then stays where it is, and
 * keeps the old one from being ended.
 */
const allGoOver = async (api: Api, to: Key, from: Got<Login>, told: Told): Promise<void> => {
  let got = from;
  for (const app of told.stop) {
    if (!got.value.apps_staying.some((one) => one.id === app.id)) continue;
    try {
      got = await goOver(api, to, app.id);
    } catch (thrown) {
      // No app by itself goes over to one that signs past its end. All at once do.
      if (toProblem(thrown).code !== "saml_key_over") throw thrown;
      await signWith(api, to, {});
      return;
    }
  }
};

/**
 * Every app goes over to another one than this, and this one ends. Pressed again, it goes on where it stopped.
 * `goes` hears of it before the first change, and not when nothing is done.
 */
export const leaveAtOnce = async (api: Api, old: Key, told: Told, goes?: () => void) => {
  let got = await api.get("/saml", {});
  if (!got.value.keys.some((key) => key.id === old.id)) {
    goes?.();
    return got;
  }
  // To end this one would leave one that lets nobody in.
  if (got.value.keys.some((key) => key.id !== old.id && !opens(key))) throw otherShut();
  await holdTo(api, got.value, [old], told);
  goes?.();
  if (activeOf(got.value)?.id === old.id) {
    if (besideOf(got.value) === undefined) got = await api.post("/saml/keys", {}, undefined);
    const other = besideOf(got.value);
    if (other !== undefined) got = await signWith(api, other, { apps_stay: true });
  }
  const to = activeOf(got.value);
  if (to !== undefined) await allGoOver(api, to, got, told);
  return end(api, old);
};

/**
 * Ends what does not open. The apps that were answered with it go over to the other one, or to a new one where none
 * opens. Never one that opens again: then whoever runs Hallkeep has put the key ring back, and every app gets in.
 * `isBoth` when whoever pressed was told that the other one goes too, since it is past its end.
 */
export const endShut = async (api: Api, shut: readonly Key[], told: Told, isBoth = false) => {
  const got = await api.get("/saml", {});
  const login = got.value;
  const still = login.keys.filter((key) => shut.some((one) => one.id === key.id));
  const [first] = still;
  if (first === undefined) return got;
  if (still.some(opens)) throw new ProblemError({ code: "saml_key_opens", ...words.opensAgain });
  const [active, beside] = [activeOf(login), besideOf(login)];
  if (active === undefined || beside === undefined) return leaveAtOnce(api, first, told);
  if (still.length === 2) {
    // There is room for two, so the one beside goes first. It ends once no app stays with it.
    await holdTo(api, login, still, told);
    if (login.apps_staying.length > 0) await signWith(api, active, {});
    await end(api, beside);
  } else if (isBoth && opens(beside)) {
    await holdTo(api, login, [first], told);
    try {
      await signWith(api, beside, { apps_stay: true });
    } catch (thrown) {
      // Whether it is past its end is for the API to say, and not for the clock of whoever is here.
      if (toProblem(thrown).code !== "saml_key_over") throw thrown;
      await end(api, beside);
    }
  }
  return leaveAtOnce(api, first, told);
};

/**
 * The new one goes again, as long as no app is answered with it and the old one opens. One that goes over to it just then
 * stays with it, and the API does not end it.
 */
export const takeAway = async (api: Api, next: Key) => {
  const got = await api.get("/saml", {});
  const login = got.value;
  if (!login.keys.some((key) => key.id === next.id)) return got;
  const old = login.keys.find((key) => key.id !== next.id);
  // It is the one that is left.
  if (old === undefined) throw appsChanged();
  if (!opens(old)) throw otherShut();
  if (answeredWith(await appsNow(api), login, next).length > 0) throw appsChanged();
  if (activeOf(login)?.id === next.id) await signWith(api, old, { apps_stay: true });
  return end(api, next);
};
