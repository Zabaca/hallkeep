import { describe, expect, test } from "bun:test";
import {
  afterSaving,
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

  test("keeps what was changed while the rest was being saved", () => {
    const sent = { title: "Mine" };
    const now = { ...saved, title: "Mine" };
    const both = change(change({}, saved, "title", "Mine"), saved, "oidc.groups_in_id_token", true);
    const left = afterSaving(both, sent, now);
    expect(changesTo(now, left)).toEqual({ "oidc.groups_in_id_token": true });
    expect(conflictsWith(now, left)).toEqual([]);

    // The same field, typed on: it rests on what was sent, so it is no conflict.
    const typedOn = afterSaving(change({}, saved, "title", "Mine 2"), sent, now);
    expect(changesTo(now, typedOn)).toEqual({ title: "Mine 2" });
    expect(conflictsWith(now, typedOn)).toEqual([]);

    // The server may write it in its own way, and that is what was saved.
    const draft = change({}, saved, "title", "Mine ");
    expect(afterSaving(draft, { title: "Mine " }, now)).toEqual({});
    // Put back to what it was before: that is a change again.
    expect(afterSaving({ title: { was: "Grafana", now: "Grafana" } }, sent, now)).toEqual({
      title: { was: "Mine", now: "Grafana" },
    });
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
