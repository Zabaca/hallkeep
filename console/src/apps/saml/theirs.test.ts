import { expect, test } from "bun:test";
import { asAsked, filledFrom, hasTheirs } from "./theirs.ts";

const said = {
  id: "https://app.example.com/saml",
  addresses: [
    { address: "https://app.example.com/saml/acs" },
    { address: "https://two.example.com/saml/acs" },
  ],
};

test("what an app says of itself fills the blanks that ask for it, and no other", () => {
  expect(filledFrom(["vanity", "entity_id", "acs_address"], said)).toEqual({
    entity_id: "https://app.example.com/saml",
    acs_address: "https://app.example.com/saml/acs",
  });
  expect(filledFrom(["entity_id", "acs_addresses"], said)["acs_addresses"]).toBe(
    "https://app.example.com/saml/acs\nhttps://two.example.com/saml/acs",
  );
  expect(filledFrom(["workspace"], said)).toEqual({});
  const nowhere = { id: "a", addresses: [] };
  expect(filledFrom(["entity_id", "acs_address", "acs_addresses"], nowhere)).toEqual({
    entity_id: "a",
  });
});

test("a file is offered only where something of it is asked for", () => {
  expect(hasTheirs(["entity_id", "acs_address"])).toBe(true);
  expect(hasTheirs(["workspace"])).toBe(false);
});

test("what was pasted is the file itself or where it is", () => {
  expect(asAsked("  <EntityDescriptor/>\n")).toEqual({ text: "<EntityDescriptor/>" });
  expect(asAsked(" https://app.example.com/metadata ")).toEqual({
    address: "https://app.example.com/metadata",
  });
});
