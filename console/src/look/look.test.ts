import { expect, test } from "bun:test";
import { advancedSet, fieldsOf, type Look, sent, shownAs, summary } from "./look.ts";

const none = {
  colour: null,
  line: null,
  help_address: null,
  terms_address: null,
  privacy_address: null,
  picture: null,
  picture_dark: null,
};
const look = (set: Partial<Look["set"]>): Look => ({
  app: null,
  set: { ...none, ...set },
  notes: [],
  shown: { ...none, ...set },
  version: 1,
});

test("what is left empty is sent as set no more, and what was not changed is not sent", () => {
  expect(sent({ colour: "", line: "Ask the front desk." })).toEqual({
    colour: null,
    line: "Ask the front desk.",
  });
  expect(sent({})).toEqual({});
});

test("the form starts with what is set here, not with what the pages show", () => {
  const inherited = { ...look({}), shown: { ...none, colour: "#1a7f64" } };
  expect(fieldsOf(inherited).colour).toBe("");
  // What the view shows is said of the pages, inherited parts and all.
  expect(shownAs(inherited)).toBe("with a colour");
});

test("a line of a list says what is set", () => {
  expect(summary(look({}))).toBe("As Hallkeep draws it");
  expect(summary(look({ colour: "#1a7f64" }))).toBe("With a colour");
  const picture = { address: "/look/picture/a/b.png", width: 24, height: 24 };
  const all = look({ picture_dark: picture, line: "Hello.", terms_address: "https://example.com" });
  expect(summary(all)).toBe("With a picture, a line of text and links");
  expect(advancedSet(all)).toBe(3);
});
