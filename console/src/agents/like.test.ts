import { describe, expect, test } from "bun:test";
import { askedFor, startsAs } from "./like.ts";

const app = { id: "a", name: "grafana", title: "Grafana" };

const key = (more: object = {}) => ({
  role: "admin" as const,
  read_only: false,
  apps: null as (typeof app)[] | null,
  created_at: "2027-01-10T09:00:00Z",
  expires_at: "2027-04-10T09:00:00Z",
  ...more,
});

const admin = { name: "deploy", role: "admin" };

/** What the form asks for when nothing on it is touched. */
const untouched = (like: ReturnType<typeof key> | undefined, agent = admin) =>
  askedFor(agent, like, startsAs(like, "90"));

describe("a new key, with nothing chosen on the form", () => {
  test.each([
    ["for every app", key(), {}],
    ["that only reads", key({ read_only: true }), { read_only: true }],
    ["for one app", key({ apps: [app] }), { apps: ["a"] }],
    ["for apps that are gone", key({ apps: [] }), { read_only: true, apps: [] }],
    ["that read one app", key({ read_only: true, apps: [app] }), { read_only: true, apps: ["a"] }],
  ])("as one %s", (_, like, narrowed) => {
    expect(untouched(like)).toEqual({ agent: "deploy", expires_in_days: 90, ...narrowed });
  });

  test("works as long as the one before", () => {
    expect(untouched(key({ expires_at: "2027-01-17T09:00:00Z" })).expires_in_days).toBe(7);
    expect(untouched(key({ expires_at: "2027-01-10T09:00:01Z" })).expires_in_days).toBe(1);
  });

  test("only reads when there is no key to go by", () => {
    expect(untouched(undefined)).toEqual({
      agent: "deploy",
      expires_in_days: 90,
      read_only: true,
    });
  });

  test("of an agent that only reads says nothing about reading", () => {
    const agent = { name: "look", role: "auditor" };
    expect(untouched(key({ role: "auditor" }), agent)).toEqual({
      agent: "look",
      expires_in_days: 90,
    });
  });
});

describe("what is chosen on the form", () => {
  test("every app, where the apps are gone and changing is chosen", () => {
    const like = key({ apps: [] });
    const chosen = { ...startsAs(like, "90"), may: "agent" as const };
    expect(askedFor(admin, like, chosen)).toEqual({ agent: "deploy", expires_in_days: 90 });
  });
});
