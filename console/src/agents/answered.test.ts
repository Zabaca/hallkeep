import { expect, test } from "bun:test";
import type { components } from "../api/schema.ts";
import type { AuditEntry } from "../log/Sentence.tsx";
import { answered } from "./answered.ts";

const asked = {
  kind: "approval_asked",
  sentence: "ops asked to make Ana an admin.",
  details: { approval: "1" },
};
const other = { kind: "group_added", sentence: "ops added the group Night.", details: {} };
const entries = [asked, other] as unknown as AuditEntry[];

const approval = (state: string, by: { id: string; name: string } | null, already = false) =>
  ({ id: "1", state, answered_by: by, done_already: already }) as components["schemas"]["Approval"];

const said = (...of: components["schemas"]["Approval"][]) =>
  answered(entries, of, "me").map((one) => one.sentence);

test("what became of a request stands beside the asking, and other lines stay", () => {
  const robin = { id: "robin", name: "Robin" };
  expect(said(approval("refused", robin))).toEqual([
    "ops asked to make Ana an admin. Robin said no.",
    "ops added the group Night.",
  ]);
  expect(said(approval("approved", { id: "me", name: "Me" }))[0]).toEndWith("You said yes.");
  expect(said(approval("waits", null))[0]).toEndWith("Still waiting.");
  expect(said(approval("expired", null))[0]).toEndWith("Nobody answered in time.");
  expect(said(approval("outdated", null, true))[0]).toEndWith("It was so already.");
});

test("a request that the API no longer shows stays as it was asked", () => {
  expect(said()[0]).toBe("ops asked to make Ana an admin.");
});
