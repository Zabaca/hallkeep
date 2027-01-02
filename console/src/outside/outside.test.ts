import { describe, expect, test } from "bun:test";
import {
  commandOf,
  customersOf,
  type Login,
  sameServer,
  stageOf,
  summary,
  whatIsSet,
} from "./outside.ts";

const login = (over: Partial<Login>): Login => ({
  id: "a",
  kind: "google",
  issuer: null,
  title: "Google",
  return_address: "https://login.example.com/outside/back/a",
  try_address: "https://login.example.com/outside/try/o/a",
  client_id: "hallkeep",
  has_secret: true,
  only_domain: null,
  only_with: null,
  lets_in: "here_or_invited",
  saml: null,
  enabled: false,
  who_could_come: "Everybody with a Google account.",
  tried_at: null,
  customers_of: [],
  version: 1,
  notes: [],
  ...over,
});

describe("an outside login", () => {
  test("has one thing to be done next", () => {
    expect(stageOf(login({ client_id: null }))).toBe("missing");
    expect(stageOf(login({ has_secret: false }))).toBe("missing");
    expect(stageOf(login({}))).toBe("untried");
    expect(stageOf(login({ tried_at: "2027-01-10T12:00:00Z" }))).toBe("ready");
    expect(stageOf(login({ enabled: true }))).toBe("on");
  });

  test("is told in a line of Settings", () => {
    expect(summary([])).toBe("None");
    expect(summary([login({})])).toBe("1 set up, not on");
    expect(summary([login({}), login({})])).toBe("2 set up, none on");
    expect(summary([login({ enabled: true }), login({})])).toBe("Google is on");
    const two = [login({ enabled: true }), login({ enabled: true, title: "GitHub" })];
    expect(summary(two)).toBe("Google and GitHub are on");
  });

  test("is made again by a command that holds no secret", () => {
    const made = login({
      kind: "open_id",
      title: "Northwind's staff",
      issuer: "https://login.northwind.example",
      only_with: { claim: "department", is: "sales" },
      lets_in: "everybody",
    });
    expect(commandOf(made)).toBe(
      "hallkeep outside-login add open-id --issuer https://login.northwind.example " +
        "--title 'Northwind'\\''s staff' --claim department=sales --lets-in everybody " +
        "--client-id hallkeep --secret-file FILE",
    );
  });

  test("that is on says all that is set of it", () => {
    const made = login({
      kind: "open_id",
      only_with: { claim: "department", is: "sales" },
      lets_in: "everybody",
    });
    expect(whatIsSet(made).map((one) => one.value)).toEqual([
      "hallkeep",
      "department = sales",
      "Everybody who comes by it",
    ]);
    expect(whatIsSet(login({ only_domain: "example.com" })).map((one) => one.value)).toEqual([
      "hallkeep",
      "example.com",
      "People who are here or invited",
    ]);
  });

  test("that leads to the same server as another one is known before it is added", () => {
    const at = (id: string, issuer: string) => login({ id, kind: "open_id", issuer, title: id });
    const there = [login({ id: "g" }), at("b", "https://login.example.com/")];
    // One of which it is not known yet what its server calls itself is the same as none.
    there.push(login({ id: "s", kind: "saml", issuer: null }));
    const found = (one: Parameters<typeof sameServer>[0], issuer: string | null) =>
      sameServer(one, there, issuer)?.id;
    expect(found({ kind: "google" }, null)).toBe("g");
    expect(found({ kind: "github" }, null)).toBeUndefined();
    expect(found({ kind: "open_id" }, " https://login.example.com ")).toBe("b");
    expect(found({ kind: "open_id" }, "https://login.example.org")).toBeUndefined();
    expect(found({ kind: "open_id" }, "")).toBeUndefined();
    expect(found({ kind: "saml" }, null)).toBeUndefined();
    expect(found({ kind: "saml" }, "")).toBeUndefined();
    there.push(login({ id: "n", kind: "saml", issuer: "urn:a/" }));
    expect(found({ kind: "saml" }, "urn:a/")).toBe("n");
    expect(found({ kind: "saml" }, "urn:a")).toBeUndefined();
    // By SAML the same name is another server, and no login is the same as itself.
    expect(found({ kind: "saml" }, "https://login.example.com/")).toBeUndefined();
    expect(found({ id: "b", kind: "open_id" }, "https://login.example.com/")).toBeUndefined();
  });

  test("names the apps to whose customers it is open", () => {
    const app = (title: string) => ({ id: title, name: title.toLowerCase(), title });
    expect(customersOf(login({}))).toBe("");
    expect(customersOf(login({ customers_of: [app("Notes"), app("Wiki")] }))).toBe(
      "Notes and Wiki",
    );
  });
});
