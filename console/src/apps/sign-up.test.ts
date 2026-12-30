import { expect, test } from "bun:test";
import { unknownIn } from "../save/draft.ts";
import {
  fieldsOf,
  KNOWN,
  needsOwner,
  opensToAll,
  type SignUp,
  sent,
  summary,
  takes,
  whoIn,
} from "./sign-up.ts";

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
  const there = { ...off, organization: wiki };
  const goes = (changes: Parameters<typeof sent>[0]) => sent(changes, there, "me@example.com");
  expect(goes({})).toEqual({});
  expect(goes({ owner: "ops@example.com", waits: false })).toEqual({ waits: false });
  expect(goes({ domains: [" a.example ", ""] })).toEqual({ domains: ["a.example"] });
  // The word alone changes nothing.
  expect(goes({ keeps_apart: true })).toEqual({});
});

test("that the last domain goes is said while people can sign up, and only then", () => {
  const some = { ...off, open: true, domains: ["a.example"] };
  expect(opensToAll(some, { domains: [" "] })).toBe(true);
  expect(opensToAll(some, { domains: ["b.example"] })).toBe(false);
  expect(opensToAll({ ...some, open: false }, { domains: [] })).toBe(false);
  expect(opensToAll({ ...some, domains: [] }, { domains: [] })).toBe(false);
});

test("each their own goes out with the word as it was said, and never with waiting for a yes", () => {
  const mine = "me@example.com";
  const goes = (changes: Parameters<typeof sent>[0], there: SignUp) => sent(changes, there, mine);
  expect(goes({ own: true, waits: true }, off)).toEqual({ own: true, keeps_apart: false });
  expect(goes({ own: true, keeps_apart: true }, off)).toEqual({ own: true, keeps_apart: true });
  // On, only what was changed. Turned on again, all of it.
  const each = { ...off, open: true, own: true };
  expect(goes({ domains: ["a.example"], waits: true }, each)).toEqual({ domains: ["a.example"] });
  const all = { ...fieldsOf({ ...each, open: false }, mine), keeps_apart: true };
  expect(goes(all, { ...each, open: false })).toEqual({
    domains: [],
    own: true,
    keeps_apart: true,
  });
  // Back to one for all it says who owns that, and who waits there.
  expect(needsOwner(each, { own: true })).toBe(false);
  expect(goes({ own: false }, each)).toEqual({ own: false, owner: mine, waits: false });
  expect(goes({ own: false, owner: "ops@example.com" }, { ...each, organization: wiki })).toEqual({
    own: false,
    waits: false,
  });
});

test("the roles that whoever signs up can take are named", () => {
  expect(takes(off)).toContain("every role that the app has. So no role may open");
  const some = { ...off, roles: [wiki, { ...wiki, title: "Staff" }] };
  expect(takes(some)).toContain("In Wiki these are: “Wiki” and “Staff”. So no role may");
  expect(takes({ ...some, more_roles: 3 })).toContain("“Wiki”, “Staff” and 3 more.");
});

test("what the page has no place for is known", () => {
  expect(unknownIn({ ...off, later: 1 }, KNOWN)).toEqual(["later"]);
});
