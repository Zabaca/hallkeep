import { useEffect, useRef, useSyncExternalStore } from "react";
import { beforeChange, type MyOrganization, whoAmI } from "../api/client.ts";
import { keptWhile, shutAway } from "../api/read.ts";
import { ProblemError } from "../lib/problem.ts";
import { mayBeSomebodyElse } from "./somebody-else.ts";
import { words } from "./who.words.ts";

/*
 * Who the pages on screen are for. Somebody else can sign in from another tab, and from then on the browser sends
 * their cookie with whatever is asked from here. So before anything is changed it is asked who is signed in, and when
 * that is or may be somebody else, nothing is sent. The pages stay, with what was typed in them and what is shown
 * only once, until whoever is there says what is to become of them. What else was read is not shown to them.
 */

type All = readonly MyOrganization[];

let drawn: All | undefined;
/** Who is signed in, while that is not surely who the pages are drawn for. */
let other: All | undefined;
const listeners = new Set<() => void>();

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

const isNamed = (all: All): boolean => all.some((one) => one.caller_id !== null);

/**
 * Takes in who is signed in. That it is somebody else is said when it first shows, again when they come to be named,
 * and each time something was not sent for it.
 */
export const nowSignedIn = (is: All, isRefused = false): void => {
  const next = drawn !== undefined && mayBeSomebodyElse(drawn, is) ? is : undefined;
  const isSaid =
    next !== undefined &&
    other !== undefined &&
    isNamed(other) === isNamed(next) &&
    !mayBeSomebodyElse(other, next);
  if (isSaid && !isRefused) return;
  other = next;
  shutAway(other !== undefined);
  for (const listener of listeners) listener();
};

export const useSomebodyElse = (): All | undefined => useSyncExternalStore(subscribe, () => other);

/** Whether somebody else is, or may be, at the browser. `onWhoIsThere` is told each time that is said anew. */
export const isSomebodyElseThere = (): boolean => other !== undefined;
export const onWhoIsThere = subscribe;

/** What the pages are to be drawn for: what was read last, unless that may be somebody else's. */
export const useDrawnFor = (read: All): All => {
  const held = useRef(read);
  if (!mayBeSomebodyElse(held.current, read)) held.current = read;
  drawn = held.current;
  useEffect(() => nowSignedIn(read), [read]);
  return held.current;
};

// A read that was refused to somebody else takes nothing off the page.
keptWhile(async () => {
  try {
    nowSignedIn((await whoAmI()).value.organizations);
  } catch {
    // It could not be asked once more. That somebody else was there when it last could still holds.
  }
  return other !== undefined;
});

beforeChange(async () => {
  try {
    const { value } = await whoAmI();
    nowSignedIn(value.organizations, true);
  } catch (thrown) {
    // Only who is there was asked. The change was not sent, so it is not "done or not".
    if (thrown instanceof ProblemError && thrown.problem.code === "unreachable") {
      throw new ProblemError(words.notAsked);
    }
    throw thrown;
  }
  if (other === undefined) return;
  const isUnsaid = !isNamed(other) && other.some((one) => one.role === null);
  throw new ProblemError(isUnsaid ? words.notSentUnsaid : words.notSent);
});
