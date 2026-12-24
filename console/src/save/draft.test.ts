import { describe, expect, test } from "bun:test";
import {
  change,
  changesTo,
  conflictsWith,
  keepMine,
  nested,
  shownOver,
  unknownIn,
  without,
} from "./draft.ts";

const saved = { title: "Grafana", "oidc.groups_in_id_token": false, addresses: ["a", "b"] };

describe("a draft", () => {
  test("sends only what differs from what is saved", () => {
    const draft = change({}, saved, "title", "Grafana 2");
    expect(shownOver(saved, draft)).toEqual({ ...saved, title: "Grafana 2" });
    expect(changesTo(saved, draft)).toEqual({ title: "Grafana 2" });
    expect(changesTo(saved, change(draft, saved, "title", "Grafana"))).toEqual({});
    expect(changesTo(saved, change({}, saved, "addresses", ["a", "b"]))).toEqual({});
    expect(changesTo(saved, change({}, saved, "addresses", ["b", "a"]))).toEqual({
      addresses: ["b", "a"],
    });
  });

  test("goes on top of what somebody else changed elsewhere", () => {
    const draft = change({}, saved, "title", "Mine");
    const now = { ...saved, "oidc.groups_in_id_token": true };
    expect(conflictsWith(now, draft)).toEqual([]);
    expect(shownOver(now, draft)).toEqual({ ...now, title: "Mine" });
    expect(changesTo(now, draft)).toEqual({ title: "Mine" });
  });

  test("never goes over what somebody else made of the same field unseen", () => {
    const draft = change({}, saved, "title", "Mine");
    const now = { ...saved, title: "Theirs" };
    expect(conflictsWith(now, draft)).toEqual(["title"]);
    // Typing on does not count as having seen it.
    expect(conflictsWith(now, change(draft, now, "title", "Mine 2"))).toEqual(["title"]);
    expect(conflictsWith(now, keepMine(draft, now, "title"))).toEqual([]);
    expect(changesTo(now, keepMine(draft, now, "title"))).toEqual({ title: "Mine" });
    expect(changesTo(now, without(draft, "title"))).toEqual({});
    // Both made the same of it.
    expect(conflictsWith({ ...saved, title: "Mine" }, draft)).toEqual([]);
  });

  test("leaves out a field that this version does not have", () => {
    const old = { gone: { was: "a", now: "b" } };
    expect(shownOver(saved, old)).toEqual(saved);
    expect(changesTo(saved, old)).toEqual({});
    expect(conflictsWith(saved, old)).toEqual([]);
  });
});

test("fields are sent as the API has them", () => {
  expect(nested({ title: "a", "oidc.x": true, "oidc.y": ["b"] })).toEqual({
    title: "a",
    oidc: { x: true, y: ["b"] },
  });
});

test("a setting that a page does not know is named, and nothing that it does", () => {
  const app = { title: "a", oidc: { x: true, y: false, z: null }, next: 1, list: [] };
  expect(unknownIn(app, ["title", "oidc.x", "list"])).toEqual(["oidc.y", "next"]);
  expect(unknownIn(app, ["title", "oidc", "next", "list"])).toEqual([]);
});
