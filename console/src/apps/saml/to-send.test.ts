import { expect, test } from "bun:test";
import { ProblemError } from "../../lib/problem.ts";
import {
  attributeOf,
  certificatesOf,
  isOurs,
  keptAttribute,
  readAfter,
  readFrom,
  takesAny,
  toSend,
  unusualOf,
  usual,
} from "./to-send.ts";

const notes = {
  ...usual,
  id: " https://notes.example.com ",
  addresses: ["notes.example.com/saml"],
};

const wrongAt = (fields: typeof usual) => {
  try {
    toSend(fields);
  } catch (thrown) {
    return thrown instanceof ProblemError ? thrown.problem.field : thrown;
  }
  return undefined;
};

test("two values are enough, and the rest goes as usual", () => {
  expect(toSend(notes)).toEqual({
    id: "https://notes.example.com",
    addresses: [{ address: "https://notes.example.com/saml" }],
    naming: { format: "email", from: "address" },
    attributes: [
      { name: "email", from: "address" },
      { name: "name", from: "name" },
    ],
    signed: "both",
  });
  expect(unusualOf(notes)).toBe(0);
});

test("what is left empty is said at its field", () => {
  expect(wrongAt({ ...notes, id: " " })).toBe("saml.id");
  expect(wrongAt({ ...notes, addresses: ["https://a.example.com", ""] })).toBe("saml.addresses[1]");
  expect(wrongAt({ ...notes, addresses: ["a.example.com", "javascript:alert(1)"] })).toBe(
    "saml.addresses[1]",
  );
  expect(wrongAt({ ...notes, attributes: ["email=address", "=name"] })).toBe("saml.attributes[1]");
  // Told by this name already, and said at the second.
  expect(wrongAt({ ...notes, attributes: ["mail=address", " mail =name"] })).toBe(
    "saml.attributes[1]",
  );
  for (const address of ["a.example.com/saml#x", "a.example.com/saml#", "me@a.example.com/saml"]) {
    expect(wrongAt({ ...notes, addresses: [address] })).toBe("saml.addresses[0]");
  }
  // An @ further on is no name.
  expect(wrongAt({ ...notes, addresses: ["a.example.com/saml/@me?x=a@b"] })).toBeUndefined();
});

test("what an app says of itself goes into the fields and out of them as it was", () => {
  const pem = (what: string) => `-----BEGIN CERTIFICATE-----\n${what}\n-----END CERTIFICATE-----\n`;
  const read = readFrom({
    id: "https://notes.example.com",
    addresses: [
      { address: "https://notes.example.com/one", number: 0 },
      { address: "https://notes.example.com/two", number: null },
    ],
    certificates: [{ pem: pem("AA==") }, { pem: pem("BB==") }],
    naming: { from: "permanent_id" },
    name_formats: ["persistent"],
  });
  const sent = toSend({ ...usual, ...read, checks: true, anyway: true });
  expect(sent.addresses).toEqual([
    { address: "https://notes.example.com/one", number: 0 },
    { address: "https://notes.example.com/two" },
  ]);
  expect(sent.naming).toEqual({ format: "persistent", from: "permanent_id" });
  expect(sent).toMatchObject({
    checks_requests: true,
    certificates: [pem("AA==").trim(), pem("BB==").trim()],
    answers_anyway: true,
  });
  // An address that was changed by hand is no longer the one that has the number.
  const moved = toSend({ ...usual, ...read, addresses: ["https://notes.example.com/three"] });
  expect(moved.addresses).toEqual([{ address: "https://notes.example.com/three" }]);
  // Its certificates count for nothing where its requests are not checked.
  expect(moved).not.toHaveProperty("certificates");
});

test("what an app does not say of itself is not filled in", () => {
  const said = { id: "a", addresses: [], certificates: [], naming: { from: "address" } };
  const any = [["unspecified"], ["unspecified", "persistent"]];
  for (const none of [[], ["transient"], ["transient", "other"], ...any]) {
    expect(readFrom({ ...said, name_formats: none })).toEqual({ id: "a" });
  }
  // It asks for that kind, so it goes over what was chosen.
  for (const kind of [["email"], ["transient", "email"], ["email", "unspecified"]]) {
    expect(readFrom({ ...said, name_formats: kind })).toEqual({ id: "a", naming: "address" });
  }
});

test("an app's word for something can have any sign in it", () => {
  const name = "https://schemas.example.com/claims?a=b";
  expect(attributeOf(keptAttribute(name, "address"))).toEqual({ name, from: "address" });
  expect(attributeOf(keptAttribute("", "name"))).toEqual({ name: "", from: "name" });
});

test("what is no certificate goes along, so that somebody says so", () => {
  expect(certificatesOf("  AB:CD \n")).toEqual(["AB:CD"]);
  expect(certificatesOf(" \n")).toEqual([]);
});

test("each that is not as usual counts once", () => {
  expect(unusualOf({ ...usual, attributes: ["mail=address"], signed: "answer" })).toBe(2);
  expect(unusualOf({ ...usual, checks: true, anyway: true })).toBe(2);
});

test("our own values are known, wherever somebody puts them", () => {
  const id = "https://login.example.com/saml/0193";
  const ours = { id, metadata_address: id, sign_in_address: `${id}/sign-in` };
  expect(isOurs(` ${id} `, ours)).toBe(true);
  expect(isOurs(`${id}/sign-in`, ours)).toBe(true);
  expect(isOurs(`<EntityDescriptor entityID="${id}"/>`, ours)).toBe(true);
  // An app may name us in its own.
  expect(isOurs(`<EntityDescriptor entityID="https://a.example.com"><a>${id}</a>`, ours)).toBe(
    false,
  );
  expect(isOurs("https://notes.example.com", ours)).toBe(false);
  expect(isOurs(id, undefined)).toBe(false);
});

test("only an app that names `unspecified` first of those made here takes any kind", () => {
  expect(takesAny(["transient", "unspecified", "email"])).toBe(true);
  for (const kinds of [[], ["transient"], ["email", "unspecified"], ["persistent"]]) {
    expect(takesAny(kinds)).toBe(false);
  }
});

const file = (id: string, more: object = {}) => ({
  id,
  addresses: [{ address: `${id}/saml`, number: null }],
  certificates: [],
  naming: { from: "address" },
  name_formats: [],
  ...more,
});

test("what a file filled in goes when the next does not say it, and what was set by hand stays", () => {
  const first = file("https://one.example.com", {
    addresses: [{ address: "https://one.example.com/saml", number: 2 }],
    certificates: [{ pem: "PEM" }],
    naming: { from: "permanent_id" },
    name_formats: ["persistent"],
  });
  const one = readAfter(usual, {}, first);
  const after = { ...usual, ...one.put };
  expect(after.naming).toBe("permanent_id");
  const second = file("https://two.example.com");
  expect(readAfter(after, one.from, second).put).toEqual({
    id: "https://two.example.com",
    addresses: ["https://two.example.com/saml"],
    numbers: [],
    naming: "address",
    certificates: "",
  });
  // Changed by hand since, it is theirs.
  const mine = { ...after, certificates: "my own" };
  expect(readAfter(mine, one.from, second).put.certificates).toBeUndefined();
  // Set by hand before any file, also where the file then says the same.
  const chosen = { ...usual, naming: "permanent_id" as const };
  const read = readAfter(chosen, {}, first);
  expect(read.from.naming).toBeUndefined();
  expect(readAfter({ ...chosen, ...read.put }, read.from, second).put.naming).toBeUndefined();
  // A file without an address takes out that of the one before.
  const nowhere = readAfter(after, one.from, { ...second, addresses: [] });
  expect(nowhere.put.addresses).toEqual([""]);
  // Two files that say the same kind of name: it is still the file's at the third.
  const again = readAfter(after, one.from, first);
  expect(again.from.naming).toBe("permanent_id");
});
