import { describe, expect, test } from "bun:test";
import { commandOf, type Login, stageOf, summary, whatIsSet } from "./outside.ts";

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
    expect(stageOf(login({ kind: "saml", client_id: null }))).toBe("saml");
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
    expect(commandOf(login({ kind: "saml" }))).toBeUndefined();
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
});
