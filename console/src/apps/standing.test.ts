import { describe, expect, test } from "bun:test";
import { type Happening, standingOf } from "./standing.ts";

const robin = { id: "1", name: "Robin Vega" };
const nobody = { id: null, name: null };
const happened = (kind: string, minute: number, actor: Happening["actor"] = robin): Happening => ({
  kind,
  at: `2027-01-10T09:${String(minute).padStart(2, "0")}:00Z`,
  reference: kind === "app_request_refused" ? `REF-${minute}` : null,
  actor,
});
/** The newest first, as the log gives it. */
const log = (...all: Happening[]) => all.reverse();

describe("how an app stands", () => {
  test("untried when nobody has opened it", () => {
    expect(standingOf(log(happened("app_added", 1), happened("access_given", 2)))).toEqual({
      state: "untried",
      changed: undefined,
      openedBefore: false,
    });
  });

  test("opened when somebody was let in since it was last changed", () => {
    const all = log(happened("app_changed", 1), happened("app_opened", 2));
    expect(standingOf(all)).toEqual({ state: "opened", at: "2027-01-10T09:02:00Z", by: robin });
  });

  test.each([
    "app_changed",
    "app_secret_made",
    "front_check_added",
    "front_check_changed",
    "proxy_key_made",
  ])("untried again after %s", (change) => {
    expect(standingOf(log(happened("app_opened", 1), happened(change, 2)))).toEqual({
      state: "untried",
      changed: "2027-01-10T09:02:00Z",
      openedBefore: true,
    });
  });

  test("wrong since the first of the faults after it last let somebody in", () => {
    const all = log(
      happened("app_opened", 1),
      happened("app_request_refused", 2),
      happened("app_refused", 3),
      happened("app_request_refused", 4, nobody),
    );
    expect(standingOf(all)).toEqual({
      state: "wrong",
      since: "2027-01-10T09:02:00Z",
      reference: "REF-4",
      openedBefore: true,
    });
  });

  test("somebody who has no access does not make it wrong", () => {
    const all = log(happened("app_opened", 1), happened("app_refused", 2));
    expect(standingOf(all).state).toBe("opened");
  });
});
