// What Hallkeep answers about somebody who leaves is hard to bring about where it could not read
// something or could not tell an app. There the answer of the program is taken and changed.

import type { Page } from "@playwright/test";
import type { Departure, LeftApp } from "../../console/src/people/departure.ts";

export type { Departure, LeftApp };

/** One app of a report: theirs through a group, never signed in to, and left to do by hand. */
export const leftApp = (title: string, more: Partial<LeftApp> = {}): LeftApp => ({
  id: crypto.randomUUID(),
  name: title.toLowerCase().replaceAll(" ", "-"),
  title,
  is_here: true,
  launch_address: null,
  access: [
    { id: crypto.randomUUID(), group: null, role: null } as unknown as LeftApp["access"][number],
  ],
  last_opened_at: null,
  sign_ins: { state: "none", at: null, why: null },
  front_check: false,
  account: "by_hand",
  account_closed_at: null,
  account_notes: [],
  account_in_app: null,
  line: null,
  ticked: null,
  anybody_may_sign_up: false,
  ...more,
});

/**
 * Has what Hallkeep answers of this person's leaving changed as given. `read` is -1 for what would
 * end, and counts from 0 each time what did end is read.
 */
export async function changed(
  page: Page,
  person: string,
  change: (report: Departure, read: number) => Partial<Departure>,
) {
  let reads = 0;
  await page.route(`**/people/${person}/departure*`, async (route) => {
    const before = new URL(route.request().url()).searchParams.get("before") === "true";
    const answer = await route.fetch();
    if (!answer.ok()) return route.fulfill({ response: answer });
    const report = (await answer.json()) as Departure;
    await route.fulfill({
      response: answer,
      json: { ...report, ...change(report, before ? -1 : reads++) },
    });
  });
}
