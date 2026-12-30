import type { Answer } from "../api/client.ts";
import { words } from "./SignUp.words.ts";

export type SignUp = Answer<"get", "/apps/{app}/sign-up">;

/** What this page has a place for. What the API says beside these is named, and never sent. */
export const KNOWN = [
  ...["app", "open", "since", "organization", "domains", "waits", "waiting", "version", "notes"],
  ...["own", "roles", "more_roles"],
];

export const fieldsOf = (set: SignUp, mine: string) => ({
  owner: mine,
  domains: set.domains as readonly string[],
  waits: set.waits,
  own: set.own,
  /** Never kept, so whoever has each make their own says it each time. */
  keeps_apart: false,
});
export type Fields = ReturnType<typeof fieldsOf>;

const named = (domains: readonly string[]) =>
  domains.map((one) => one.trim()).filter((one) => one !== "");

/** Whether one organization for all is to be made by it, which somebody has to own. */
export const needsOwner = (set: SignUp, { own }: Pick<Fields, "own">): boolean =>
  !own && set.organization === null;

/**
 * Only what was changed goes out, so nothing of what somebody else has set, and with it what the API needs for that.
 * Whoever has each make their own says that the app keeps them apart, or that they have not. Whoever goes back to one
 * for all says who waits there: that was hidden while it was of no concern, and may be set.
 */
export const sent = (changes: Partial<Fields>, there: SignUp, mine: string) => {
  const { domains, own, keeps_apart = false } = changes;
  const each = own ?? there.own;
  const waits = changes.waits ?? (own === false ? there.waits : undefined);
  return {
    ...(needsOwner(there, { own: each }) ? { owner: changes.owner ?? mine } : {}),
    ...(domains === undefined ? {} : { domains: named(domains) }),
    ...(waits === undefined || each ? {} : { waits }),
    ...(own === undefined ? {} : { own }),
    ...(own === true ? { keeps_apart } : {}),
  };
};

/** Whom these let in, in a sentence. */
export const whoIn = (domains: readonly string[]): string =>
  named(domains).length === 0 ? words.anybody : words.only(named(domains));

/** The roles that whoever signs up can give themselves, in a sentence. */
export const takes = (set: SignUp): string => {
  const all = set.roles.map((role) => `“${role.title}”`);
  return words.takes(set.app.title, set.more_roles > 0 ? [...all, `${set.more_roles} more`] : all);
};

/** The same of what is set, for the app's page. */
export const summary = (set: SignUp): string => (set.open ? whoIn(set.domains) : words.nobody);

/** Whether saving this lets every address in, where only some are let in now. */
export const opensToAll = (set: SignUp, { domains }: Pick<Fields, "domains">): boolean =>
  set.open && set.domains.length > 0 && named(domains).length === 0;

/** Of the settings that the form has a place for, where waiting for a yes is none for each their own. */
export const unusualIn = (set: SignUp, each: boolean): number =>
  [set.domains.length > 0, set.waits && !each].filter(Boolean).length;
