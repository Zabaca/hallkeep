import { describe, expect, test } from "bun:test";
import { fromLog, type Happening, lastIn, signInsOf } from "./standing.ts";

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

describe("whether an app gets people in, as the log has it", () => {
  test("never tried when nobody has come to it", () => {
    const all = log(happened("app_added", 1), happened("access_given", 2));
    expect(fromLog(all).state).toBe("never_tried");
    expect(lastIn(all)).toBeUndefined();
  });

  test("works when somebody was let in since it was last changed", () => {
    const all = log(happened("app_changed", 1), happened("app_opened", 2));
    expect(fromLog(all)).toMatchObject({ state: "works", last_at: "2027-01-10T09:02:00Z" });
    expect(lastIn(all)?.actor).toEqual(robin);
  });

  test.each([
    "app_changed",
    "app_secret_made",
    "front_check_added",
    "front_check_changed",
    "proxy_key_made",
  ])("not known after %s", (change) => {
    expect(fromLog(log(happened("app_opened", 1), happened(change, 2))).state).toBe("not_known");
  });

  test("stopped since the first of the faults after it last let somebody in", () => {
    const all = log(
      happened("app_opened", 1),
      happened("app_request_refused", 2),
      happened("app_refused", 3),
      happened("app_request_refused", 4, nobody),
    );
    expect(fromLog(all)).toEqual({
      state: "stopped",
      last_at: null,
      reference: "REF-4",
      stopped_since: "2027-01-10T09:02:00Z",
    });
  });

  test("somebody who has no access does not stop it", () => {
    const all = log(happened("app_opened", 1), happened("app_refused", 2));
    expect(fromLog(all).state).toBe("works");
  });

  test("the field of the API is read when the app has it", () => {
    const said = { state: "works" as const, last_at: null, reference: null, stopped_since: null };
    expect(signInsOf({ sign_ins: said })).toBe(said);
    expect(signInsOf({ sign_ins: null })).toBeUndefined();
    expect(signInsOf({})).toBeUndefined();
  });
});
