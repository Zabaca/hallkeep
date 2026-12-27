import { describe, expect, test } from "bun:test";
import { type Explanation, type SignIns, stageOf } from "./stage.ts";

const said = (state: SignIns["state"], more: Partial<SignIns> = {}): SignIns => ({
  state,
  ever_worked: true,
  last_at: null,
  reference: null,
  stopped_since: null,
  why: null,
  why_since: null,
  unfinished: null,
  ...more,
});

const never = { ever_worked: false };

const page = {
  enabled: true,
  nowhere: false,
  seen: undefined,
  again: undefined,
  signIns: said("never_tried", never),
};

const AT = "2027-01-10T09:30:00Z";

const seen = (outcome: "opened" | "stopped", fetched: "done" | "not_reached") =>
  ({
    outcome,
    at: AT,
    steps: [{ step: "fetched", state: fetched, detail: "" }],
  }) as unknown as Explanation;

const of = (signIns: SignIns) => stageOf({ ...page, signIns });

describe("what a page of an app leads with", () => {
  test("off and nowhere come before all else", () => {
    expect(stageOf({ ...page, enabled: false }).is).toBe("off");
    expect(stageOf({ ...page, nowhere: true, signIns: said("works") }).is).toBe("nowhere");
  });

  test("the reader's own try says more than what was read before", () => {
    const stopped = { ...page, signIns: said("works"), seen: seen("stopped", "not_reached") };
    expect(stageOf(stopped).is).toBe("stuck");
    const through = { ...page, signIns: said("stopped"), seen: seen("opened", "done") };
    expect(stageOf(through)).toEqual({ is: "works", just: true, at: AT, seen: through.seen });
    // Sent back, and the app has not come yet.
    expect(stageOf({ ...page, seen: seen("opened", "not_reached") }).is).toBe("new");
  });

  test("after a press that mends it there is the app to open", () => {
    const after = { ...page, signIns: said("not_known"), again: { mended: true as const } };
    expect(stageOf(after)).toEqual({ is: "again", after: { mended: true } });
  });

  test("what the API says of an app that worked", () => {
    expect(of(said("works", { last_at: AT }))).toEqual({ is: "works", just: false, at: AT });
    // Something stopped beside it says nothing against it.
    expect(of(said("works", { reference: "A" })).is).toBe("works");
    expect(of(said("stopped", { reference: "A", stopped_since: AT }))).toEqual({
      is: "stuck",
      reference: "A",
      since: AT,
    });
    expect(of(said("stopped")).is).toBe("unfinished");
  });

  test("a request in the name of an app that nobody got into does not lead its page", () => {
    expect(of(said("never_tried", never))).toEqual({ is: "new", tried: false });
    expect(of(said("stopped", { ...never, reference: "A" }))).toEqual({ is: "new", tried: true });
    expect(of(said("stopped", never))).toEqual({ is: "new", tried: true });
    expect(of(said("not_known", { ...never, why: "changed", why_since: AT })).is).toBe("new");
  });

  test("why it is not known", () => {
    expect(of(said("not_known", { why: "changed", why_since: AT }))).toEqual({
      is: "changed",
      since: AT,
    });
    const lost = { why: "unfinished" as const, why_since: AT, unfinished: 3, reference: "A" };
    expect(of(said("not_known", lost))).toEqual({
      is: "doubtful",
      times: 3,
      since: AT,
      reference: "A",
    });
    expect(of(said("not_known", { why: "long_ago" })).is).toBe("unknown");
    expect(of(said("not_known")).is).toBe("unknown");
    expect(stageOf({ ...page, signIns: undefined }).is).toBe("unknown");
  });
});
