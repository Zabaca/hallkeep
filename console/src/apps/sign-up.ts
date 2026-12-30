import type { Answer } from "../api/client.ts";
import { words } from "./SignUp.words.ts";

export type SignUp = Answer<"get", "/apps/{app}/sign-up">;

/** What this page has a place for. What the API says beside these is named, and never sent. */
export const KNOWN = [
  ...["app", "open", "since", "organization", "domains", "waits", "waiting", "version", "notes"],
  ...["own", "roles", "more_roles"],
];

/** Whether each makes an organization of their own. Nothing here changes it, and no word here is untrue of it. */
export const makeTheirOwn = (set: SignUp): boolean => "own" in set && set.own === true;

export const fieldsOf = (set: SignUp, mine: string) => ({
  owner: mine,
  domains: set.domains as readonly string[],
  waits: set.waits,
});
export type Fields = ReturnType<typeof fieldsOf>;

const named = (domains: readonly string[]) =>
  domains.map((one) => one.trim()).filter((one) => one !== "");

/** Only what was changed goes out, so nothing of what somebody else has set. */
export const sent = ({ domains, waits }: Partial<Fields>) => ({
  ...(domains === undefined ? {} : { domains: named(domains) }),
  ...(waits === undefined ? {} : { waits }),
});

/** Whom these let in, in a sentence. */
export const whoIn = (domains: readonly string[]): string =>
  named(domains).length === 0 ? words.anybody : words.only(named(domains));

/** The same of what is set, for the app's page. */
export const summary = (set: SignUp): string => (set.open ? whoIn(set.domains) : words.nobody);

/** Whether saving this lets every address in, where only some are let in now. */
export const opensToAll = (set: SignUp, { domains }: Pick<Fields, "domains">): boolean =>
  set.open && set.domains.length > 0 && named(domains).length === 0;

export const unusualIn = (set: SignUp): number =>
  [set.domains.length > 0, set.waits].filter(Boolean).length;
