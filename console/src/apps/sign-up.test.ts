import { expect, test } from "bun:test";
import { unknownIn } from "../save/draft.ts";
import { KNOWN, makeTheirOwn, opensToAll, type SignUp, sent, summary, whoIn } from "./sign-up.ts";

const wiki = { id: "1", name: "wiki", title: "Wiki" };
const off: SignUp = {
  app: wiki,
  open: false,
  since: null,
  organization: null,
  domains: [],
  waits: false,
  waiting: 0,
  own: false,
  roles: [],
  more_roles: 0,
  version: 1,
  notes: [],
};

test("who can sign up is said in one sentence", () => {
  expect(summary(off)).toBe("Nobody can sign up by themselves.");
  const open = { ...off, open: true };
  expect(summary(open)).toBe("Anybody with an email address can sign up by themselves.");
  expect(summary({ ...open, domains: ["a.example", "b.example", "c.example"] })).toBe(
    "Whoever has an address at a.example, b.example or c.example can sign up by themselves.",
  );
  // An empty line in the form is no domain, so every address counts.
  expect(whoIn([" "])).toBe("Anybody with an email address can sign up by themselves.");
});

test("only what was changed is sent, and never what the page has no place for", () => {
  expect(sent({})).toEqual({});
  expect(sent({ owner: "ops@example.com", waits: false })).toEqual({ waits: false });
  expect(sent({ domains: [" a.example ", ""] })).toEqual({ domains: ["a.example"] });
});

test("that the last domain goes is said while people can sign up, and only then", () => {
  const some = { ...off, open: true, domains: ["a.example"] };
  expect(opensToAll(some, { domains: [" "] })).toBe(true);
  expect(opensToAll(some, { domains: ["b.example"] })).toBe(false);
  expect(opensToAll({ ...some, open: false }, { domains: [] })).toBe(false);
  expect(opensToAll({ ...some, domains: [] }, { domains: [] })).toBe(false);
});

test("that each makes an organization of their own is said once the API says it", () => {
  expect(makeTheirOwn(off)).toBe(false);
  expect(makeTheirOwn({ ...off, own: true } as SignUp)).toBe(true);
  expect(unknownIn({ ...off, own: true, later: 1 }, KNOWN)).toEqual(["later"]);
});
