import { useEffect, useRef, useSyncExternalStore } from "react";
import { beforeChange, type MyOrganization, whoAmI } from "../api/client.ts";
import { ProblemError } from "../lib/problem.ts";
import { words } from "./SessionOver.words.ts";
import { isSomebodyElse } from "./somebody-else.ts";

/*
 * Who the pages on screen are for. Somebody else can sign in from another tab, and from then on the browser sends
 * their cookie with whatever is pressed here. So before anything is changed it is asked who is signed in, and when
 * that is somebody else, nothing is sent. The pages stay, with what was typed in them, until whoever is there says
 * what is to become of them.
 */

type All = readonly MyOrganization[];

let drawn: All | undefined;
let other: All | undefined;
const listeners = new Set<() => void>();

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/**
 * Takes in who is signed in. That it is somebody else is said when it first shows, and again each time
 * something was not sent for it.
 */
export const nowSignedIn = (is: All, isRefused = false): void => {
  const next = drawn !== undefined && isSomebodyElse(drawn, is) ? is : undefined;
  if (!isRefused && next !== undefined && other !== undefined && !isSomebodyElse(other, next))
    return;
  other = next;
  for (const listener of listeners) listener();
};

export const useSomebodyElse = (): All | undefined => useSyncExternalStore(subscribe, () => other);

/** What the pages are to be drawn for: what was read last, unless that is somebody else's. */
export const useDrawnFor = (read: All): All => {
  const held = useRef(read);
  if (!isSomebodyElse(held.current, read)) held.current = read;
  drawn = held.current;
  useEffect(() => nowSignedIn(read), [read]);
  return held.current;
};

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
  if (other !== undefined) throw new ProblemError(words.notSent);
});
