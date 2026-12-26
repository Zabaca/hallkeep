// What makes a run red, with answers made up here. Needs neither the suite nor Docker.

import { expect, test } from "bun:test";
import real from "./expected.json";
import { type Expected, judge, type Ran, type Reason } from "./judge.ts";
import type { Entry } from "./suite.ts";

const WARNING = { result: "WARNING", src: "VerifyScopes", msg: "claims are missing" };
const FAILURE = { result: "FAILURE", src: "CheckNonce", msg: "the nonce is wrong" };

const EXPECTED: Expected = {
  config: { discovery: "PASSED" },
  basic: {
    server: "PASSED",
    profile: {
      result: "WARNING",
      lines: [{ ...WARNING, missing_items: ["gender", "website"] }],
      why: "Hallkeep knows neither.",
    },
    phone: { result: "SKIPPED", why: "Hallkeep keeps none." },
    login: { result: "REVIEW", shows: "Sign in", why: "A person has to look." },
    broken: { result: "FAILED", lines: [FAILURE], why: "Made up." },
  },
};

const entry = (line: object): Entry =>
  ({ _id: "a1", testId: "b2", time: 3, requirements: ["OIDCC-5.4"], ...line }) as unknown as Entry;

/** A run in which all is as expected, but for what is given of one module. */
function run(module = "", change: Partial<Ran> = {}): Ran[] {
  const one = (plan: string, module: string, result: string, more: Partial<Ran> = {}): Ran => ({
    ...{ plan, module, result, log: [entry({ src: "Any", msg: "", result: "SUCCESS" })] },
    ...{ pictures: [], ...more },
  });
  return [
    one("config", "discovery", "PASSED"),
    one("basic", "server", "PASSED"),
    // The suite's lists come in any order.
    one("basic", "profile", "WARNING", {
      log: [entry({ missing_items: ["website", "gender"], ...WARNING })],
    }),
    one("basic", "phone", "SKIPPED"),
    one("basic", "login", "REVIEW", { pictures: ["Sign in"] }),
    one("basic", "broken", "FAILED", { log: [entry(FAILURE)] }),
  ].map((ran) => (ran.module === module ? { ...ran, ...change } : ran));
}

/** What is wrong, each with its module. */
const wrong = (ran: Ran[], only?: string) =>
  judge(EXPECTED, ran, only).flatMap((row) => row.wrong.map((said) => `${row.module}: ${said}`));

test("a run that is as expected has nothing wrong, and the reasons with it", () => {
  expect(wrong(run())).toEqual([]);
  expect(judge(EXPECTED, run()).map((row) => row.why)).toContain("Hallkeep keeps none.");
});

test("a module or a whole plan that did not run is wrong", () => {
  const gone = "it is expected and did not run";
  expect(wrong(run().filter((ran) => ran.plan !== "config"))).toEqual([`discovery: ${gone}`]);
  expect(wrong(run().filter((ran) => ran.module !== "server"))).toEqual([`server: ${gone}`]);
  expect(wrong([])).toHaveLength(6);
});

test("when some modules are asked for, only those have to run", () => {
  const some = run().filter((ran) => ran.module === "server");
  expect(wrong(some, "server")).toEqual([]);
  expect(wrong([], "server")).toHaveLength(1);
});

test("a module that is new, in a plan that does not expect it, or there twice is wrong", () => {
  const [discovery, ...others] = run();
  if (!discovery) throw new Error();
  const more = (change: Partial<Ran>) => wrong([discovery, ...others, { ...discovery, ...change }]);
  expect(more({ module: "logout" })).toEqual(["logout: it is new, and not expected"]);
  expect(more({ plan: "logout" })).toEqual(["discovery: it is new, and not expected"]);
  expect(more({})).toEqual(["discovery: it ran twice"]);
});

test("another end than the expected one is wrong, better or worse", () => {
  for (const [module, result] of [
    ["server", "FAILED"],
    ["server", "WARNING"],
    ["server", "SKIPPED"],
    ["server", "INTERRUPTED"],
    ["server", "WAITING"],
    ["server", ""],
    ["phone", "PASSED"],
    ["login", "PASSED"],
  ] as const) {
    const said = wrong(run(module, { result }));
    expect(said[0]).toStartWith(`${module}: it ended as ${result} and not as `);
  }
});

test("an end as FAILED or WARNING that no line explains is wrong, even where it is expected", () => {
  const bare: Expected = { config: { discovery: { result: "FAILED", why: "Made up." } } };
  const [discovery] = run("discovery", { result: "FAILED" });
  if (!discovery) throw new Error();
  const [row] = judge(bare, [discovery]);
  expect(row?.wrong).toEqual(["it ended as FAILED, and no line says why"]);
  expect(wrong(run("broken", { log: [] }))).toHaveLength(2);
  expect(wrong(run("profile", { log: [] }))).toHaveLength(2);
});

test("a line is held against all that it names, and not only its condition", () => {
  const profile = (line: object) => wrong(run("profile", { log: [entry(line)] }));
  const good = { ...WARNING, missing_items: ["gender", "website"] };
  expect(profile(good)).toEqual([]);
  for (const line of [
    { ...good, missing_items: ["gender", "name", "website"] },
    { ...good, missing_items: ["gender"] },
    { ...good, msg: "claims are wrong" },
    { ...good, actual_scope_items: ["sub"] },
    { ...good, result: "FAILURE" },
    WARNING,
  ]) {
    const said = profile(line);
    expect(said[0]).toStartWith("profile: not expected: ");
    expect(said[1]).toStartWith("profile: expected and not there: ");
  }
});

test("of an ID token in a line the names of its claims count, and not what they say", () => {
  const src = "EnsureIdTokenDoesNotContainNonRequestedClaims";
  const line = { ...WARNING, src, supplied: ["sub", "exp", "organization"] };
  const why = "Made up, and long enough.";
  const wanted: Expected = { basic: { server: { result: "WARNING", lines: [line], why } } };
  const told = (supplied: unknown) => {
    const log = [entry({ ...line, supplied })];
    const ran = run("server", { result: "WARNING", log }).filter((one) => one.module === "server");
    return judge(wanted, ran).flatMap((row) => row.wrong);
  };
  expect(told({ exp: 1, organization: { id: "a" }, sub: "b" })).toEqual([]);
  expect(told({ exp: 2, organization: { id: "c" }, sub: "d" })).toEqual([]);
  expect(told({ exp: 2, organization: {}, sub: "d", email: "e" })).toHaveLength(2);
  expect(told({ exp: 2, sub: "d" })).toHaveLength(2);
  expect(told(undefined)).toHaveLength(2);
});

test("in the line of any other condition what is supplied counts as it is", () => {
  const why = "Made up, and long enough.";
  const told = (supplied: unknown) => {
    const line = { ...WARNING, supplied: { sub: "a" } };
    const wanted: Expected = { basic: { server: { result: "WARNING", lines: [line], why } } };
    const log = [entry({ ...WARNING, supplied })];
    const ran = run("server", { result: "WARNING", log }).filter((one) => one.module === "server");
    return judge(wanted, ran).flatMap((row) => row.wrong);
  };
  expect(told({ sub: "a" })).toEqual([]);
  expect(told({ sub: "b" })).toHaveLength(2);
  expect(told(["sub"])).toHaveLength(2);
});

test("a line more than expected is wrong, also in a module that passed", () => {
  expect(wrong(run("server", { log: [entry(WARNING)] }))).toHaveLength(1);
  expect(wrong(run("broken", { log: [entry(FAILURE), entry(FAILURE)] }))).toHaveLength(1);
});

test("a picture of something else, or none, is wrong", () => {
  expect(wrong(run("login", { pictures: ["Your apps"] }))).toHaveLength(1);
  expect(wrong(run("login", { pictures: ["Sign in", "Your apps"] }))).toHaveLength(1);
  expect(wrong(run("login", { pictures: [] }))).toEqual(["login: there is no picture"]);
});

test("expected.json gives a reason for whatever is no plain pass", () => {
  const all = Object.values(real as Expected).flatMap((modules) => Object.values(modules));
  expect(all).toHaveLength(49);
  const reasons = all.filter((one): one is Reason => one !== "PASSED");
  expect(reasons).toHaveLength(18);
  for (const { why, result, shows, lines = [] } of reasons) {
    expect(why.length).toBeGreaterThan(20);
    expect(shows !== undefined).toBe(result === "REVIEW");
    expect(lines.length > 0).toBe(["WARNING", "FAILED"].includes(result));
  }
});
