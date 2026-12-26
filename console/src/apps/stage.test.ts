import { describe, expect, test } from "bun:test";
import { type Explanation, stageOf } from "./stage.ts";
import type { SignIns } from "./standing.ts";

const said = (state: SignIns["state"], more: Partial<SignIns> = {}): SignIns => ({
  state,
  last_at: null,
  reference: null,
  stopped_since: null,
  ...more,
});

const page = {
  enabled: true,
  nowhere: false,
  seen: undefined,
  again: undefined,
  signIns: said("never_tried"),
  worked: false,
  added: false,
};

const seen = (outcome: "opened" | "stopped", fetched: "done" | "not_reached") =>
  ({
    outcome,
    at: "2027-01-10T09:30:00Z",
    steps: [{ step: "fetched", state: fetched, detail: "" }],
  }) as unknown as Explanation;

describe("what a page of an app leads with", () => {
  test("off and nowhere come before all else", () => {
    expect(stageOf({ ...page, enabled: false }).is).toBe("off");
    expect(stageOf({ ...page, nowhere: true, signIns: said("works") }).is).toBe("nowhere");
  });

  test("the reader's own try says more than what was read before", () => {
    const stopped = { ...page, signIns: said("works"), seen: seen("stopped", "not_reached") };
    expect(stageOf(stopped).is).toBe("stuck");
    const through = { ...page, signIns: said("stopped"), seen: seen("opened", "done") };
    expect(stageOf(through)).toEqual({ is: "works", just: true, at: "2027-01-10T09:30:00Z" });
    // Sent back, and the app has not come yet.
    expect(stageOf({ ...page, seen: seen("opened", "not_reached") }).is).toBe("new");
  });

  test("after a press that mends it there is the app to open", () => {
    const after = { ...page, signIns: said("not_known"), again: { mended: true as const } };
    expect(stageOf(after)).toEqual({ is: "again", after: { mended: true } });
  });

  test("what the API says of it", () => {
    const worked = { ...page, worked: true };
    expect(stageOf({ ...worked, signIns: said("works") }).is).toBe("works");
    expect(stageOf({ ...worked, signIns: said("stopped", { reference: "A" }) }).is).toBe("stuck");
    expect(stageOf({ ...worked, signIns: said("stopped") }).is).toBe("unfinished");
    expect(stageOf(page).is).toBe("new");
  });

  test("a request in the name of an app that nobody got into does not lead its page", () => {
    expect(stageOf({ ...page, signIns: said("stopped", { reference: "A" }) }).is).toBe("new");
    expect(stageOf({ ...page, signIns: said("stopped") }).is).toBe("new");
  });

  test("changed and never in is still being set up, and changed after it worked is not", () => {
    expect(stageOf({ ...page, signIns: said("not_known") }).is).toBe("new");
    expect(stageOf({ ...page, signIns: said("not_known"), worked: true }).is).toBe("unknown");
    expect(stageOf({ ...page, signIns: undefined }).is).toBe("unknown");
    expect(stageOf({ ...page, signIns: undefined, added: true }).is).toBe("new");
  });
});
