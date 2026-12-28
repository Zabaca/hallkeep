import { expect, test } from "bun:test";
import { changeOf, differs, heldOf, readOver, type Saml, unusualIn } from "./changing.ts";

const pem = "-----BEGIN CERTIFICATE-----\nAA==\n-----END CERTIFICATE-----";
const notes: Saml = {
  id: "https://notes.example.com",
  addresses: [
    { address: "https://notes.example.com/one", number: 1 },
    { address: "https://notes.example.com/two", number: null },
  ],
  certificates: ["AB:CD"],
  checks_requests: false,
  naming: { format: "unspecified", from: "address", within: "here", meant_for: null },
  attributes: [
    { name: "email", from: "address" },
    { name: "name", from: "name" },
  ],
  signed: "both",
  answers_anyway: false,
};

test("only what was changed is sent, and the rare settings are left alone", () => {
  expect(changeOf(notes, {})).toEqual({});
  expect(changeOf(notes, { signed: "answer" })).toEqual({ signed: "answer" });
  // The number stays with the address that has it.
  const moved = ["https://notes.example.net/one", "https://notes.example.com/one"];
  expect(changeOf(notes, { addresses: moved })).toEqual({
    addresses: [
      { address: "https://notes.example.net/one" },
      { address: "https://notes.example.com/one", number: 1 },
    ],
  });
  expect(changeOf(notes, { naming: "permanent_id" })).toEqual({ naming: { from: "permanent_id" } });
  // Those that it has are sent by their fingerprints, or they would be gone.
  expect(changeOf(notes, { certificates: pem })).toEqual({ certificates: ["AB:CD", pem] });
  expect(changeOf(notes, { kept: [] })).toEqual({ certificates: [] });
});

test("what the app says of itself now goes over what the fields hold", () => {
  const said = {
    id: "https://notes.example.net",
    addresses: [{ address: "https://notes.example.net/saml", number: 0 }],
    certificates: [
      { pem: `${pem}\n`, fingerprint: "EF:01", ends_at: "2032-01-01T00:00:00Z" },
      { pem: "-----BEGIN CERTIFICATE-----", fingerprint: "AB:CD", ends_at: "2032-01-01T00:00:00Z" },
    ],
    signs_requests: false,
    name_formats: ["persistent"],
    naming: { format: "persistent", from: "permanent_id" },
    same_id: [],
    notes: [],
  };
  const held = heldOf(notes);
  expect(readOver(said, held)).toEqual({
    id: "https://notes.example.net",
    addresses: ["https://notes.example.net/saml"],
    numbers: ["0 https://notes.example.net/saml"],
    naming: "permanent_id",
    kept: ["AB:CD"],
    certificates: pem,
  });
  // What it does not say stays as it is, above all what people are called.
  const note = { code: "saml_name_format_not_said", detail: "", fix: "" };
  expect(readOver({ ...said, addresses: [], certificates: [], notes: [note] }, held)).toEqual({
    id: "https://notes.example.net",
  });
});

test("a change reads as what was and what will be", () => {
  expect(differs(notes, notes)).toEqual([]);
  const is: Saml = {
    ...notes,
    addresses: [{ address: "https://notes.example.net/saml", number: null }],
    naming: { ...notes.naming, format: "persistent", from: "permanent_id" },
    attributes: [],
    answers_anyway: true,
  };
  expect(differs(notes, is).map(({ id, was, is }) => [id, was, is])).toEqual([
    [
      "addresses",
      "https://notes.example.com/one (its number 1), https://notes.example.com/two",
      "https://notes.example.net/saml",
    ],
    ["naming", "their address, as unspecified", "a permanent ID, as persistent"],
    ["attributes", "email: their address, name: their name", "Nothing"],
    ["anyway", "No", "Yes"],
  ]);
  expect([unusualIn(notes), unusualIn(is)]).toEqual([0, 2]);
});
