// A made-up report on somebody who leaves, of the shape that ticket "leaving" settled. The program
// does not write it yet: once it does, the tests ask the program and this goes.

import type { Page } from "@playwright/test";
import type { Departure, LeftApp } from "../../console/src/people/departure.ts";

export type { Departure, LeftApp };

const DAY = 24 * 60 * 60 * 1000;

/** One app of the report: theirs through a group, never signed in to, and left to do by hand. */
export const leftApp = (title: string, more: Partial<LeftApp> = {}): LeftApp => ({
  id: crypto.randomUUID(),
  name: title.toLowerCase().replaceAll(" ", "-"),
  title,
  is_here: true,
  launch_address: null,
  access: [{ id: crypto.randomUUID(), group: null, role: null }],
  last_opened_at: null,
  sign_ins: { state: "none", at: null, why: null },
  front_check: false,
  account: "by_hand",
  ...more,
});

/**
 * Has the report on this person answered as given: what would happen with `before`, and what did
 * otherwise, which `after` can say anew each time it is read.
 */
export async function reports(
  page: Page,
  person: { id: string; name: string; address: string },
  report: Partial<Departure>,
  after?: (read: number) => Partial<Departure>,
) {
  const ended = Date.now();
  let read = 0;
  await page.route(`**/people/${person.id}/departure*`, async (route) => {
    const before = new URL(route.request().url()).searchParams.get("before") === "true";
    const happened = {
      at: new Date(ended).toISOString(),
      by: { kind: "person", id: null, name: "Robin Vega" },
      tokens_until: new Date(ended + 5 * 60_000).toISOString(),
      kept_until: new Date(ended + 40 * DAY).toISOString(),
    };
    const whole: Departure = {
      person,
      ...(before ? { at: null, by: null, tokens_until: null, kept_until: null } : happened),
      roles: [],
      groups: [],
      apps: [],
      keys: [],
      invitations: [],
      files: [],
      log_since: new Date(ended - 365 * DAY).toISOString(),
      unread: [],
      ...report,
      ...(before ? {} : after?.(read++)),
    };
    await route.fulfill({ json: whole });
  });
}
