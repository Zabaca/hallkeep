/*
 * What is shown once is taken in only while nobody else is found to be there. An answer that comes once somebody else
 * is there loses it here, and which thing it was of is kept for whoever asked, to be said to them once they are back:
 * a key that was made works, and a link lets somebody in. Ids alone are kept. An app's secrets: `apps/made.ts`.
 */

import { useMemo, useSyncExternalStore } from "react";
import { useOrganization } from "../api/organization.ts";
import { isSomebodyElseThere } from "../session/who.ts";

export type Unseen = { invitation: string } | { agent: string; key: string };

/** An answer as it may be taken in. */
type Taken<A> = A & { unseen?: true };

const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

/** A person has an id of their own in each organization. */
const nameOf = (caller: string) => `hallkeep:unseen:${caller}`;
const textOf = (name: string) => localStorage.getItem(name) ?? "[]";
const allIn = (text: string) => JSON.parse(text) as Unseen[];
const idOf = (of: Unseen) => ("key" in of ? of.key : of.invitation);

const keep = (name: string, all: readonly Unseen[]) => {
  if (all.length === 0) localStorage.removeItem(name);
  else localStorage.setItem(name, JSON.stringify(all));
  for (const listener of listeners) listener();
};

/** Gives the answer as it may be taken in: with somebody else there, without its `field`. */
export const useForMaker = () => {
  const name = nameOf(useOrganization().caller.id);
  return <A>(answer: A, field: keyof A, of: Unseen): Taken<A> => {
    if (!isSomebodyElseThere() || answer[field] === null) return answer as Taken<A>;
    keep(name, [...allIn(textOf(name)), of]);
    return { ...answer, [field]: null, unseen: true };
  };
};

export type ForMaker = ReturnType<typeof useForMaker>;

/** What the reader asked for and nobody saw, and the way to stop saying it of one. */
export const useUnseen = () => {
  const name = nameOf(useOrganization().caller.id);
  const text = useSyncExternalStore(subscribe, () => textOf(name));
  const all = useMemo(() => allIn(text), [text]);
  const forget = (of: Unseen) =>
    keep(
      name,
      allIn(textOf(name)).filter((one) => idOf(one) !== idOf(of)),
    );
  return { all, forget };
};
