import { describe, expect, test } from "bun:test";
import { commandOf, forPeople, safeOf } from "./explaining.ts";

const at = "/api/v1/organizations/1";
const request = (method: string, path: string, body: Record<string, unknown> | null) => ({
  method,
  path: `${at}${path}`,
  body: body as Record<string, never> | null,
  fill_in: [],
});

describe("what is offered as a button", () => {
  test("an address of the app, access, and turning it on", () => {
    const oidc = { redirect_addresses: ["https://wiki.example.com/back"] };
    expect(safeOf([request("PATCH", "/apps/wiki", { oidc })])).toEqual({
      kind: "address",
      field: "redirect_addresses",
      wanted: oidc.redirect_addresses,
    });
    expect(safeOf([request("POST", "/access", { app: "wiki", person: "1" })])).toEqual({
      kind: "access",
      app: "wiki",
      person: "1",
    });
    expect(safeOf([request("PATCH", "/apps/wiki", { enabled: true })])).toEqual({ kind: "on" });
  });

  test.each([
    ["a new secret", request("POST", "/apps/wiki/secret", null)],
    ["doing without PKCE", request("PATCH", "/apps/wiki", { oidc: { pkce_required: false } })],
    ["refresh tokens", request("PATCH", "/apps/wiki", { oidc: { offline_access: true } })],
    ["other rules", request("PATCH", "/rules", { second_step: false })],
    ["an offer", request("POST", "/apps/wiki/offers", { to: "1" })],
    ["turning it off", request("PATCH", "/apps/wiki", { enabled: false })],
    [
      "an address with something else",
      request("PATCH", "/apps/wiki", {
        oidc: { redirect_addresses: [], pkce_required: false },
      }),
    ],
  ])("never %s", (_, one) => {
    expect(safeOf([one])).toBeUndefined();
  });

  test("never more than one request at once", () => {
    const one = request("PATCH", "/apps/wiki", { enabled: true });
    expect(safeOf([one, one])).toBeUndefined();
    expect(safeOf([])).toBeUndefined();
  });
});

describe("the words of a fix", () => {
  const detail =
    'Set the address in Wiki to https://wiki.example.com/back, letter for letter. Then send it as "redirect_addresses" with "PATCH /api/v1/organizations/1/apps/wiki". What is sent takes the place of all of them.';

  test("leave out what is said to a program", () => {
    expect(forPeople("Turn on PKCE in Wiki.")).toBe("Turn on PKCE in Wiki.");
    expect(forPeople(detail, "Add it under Advanced.")).toBe(
      "Set the address in Wiki to https://wiki.example.com/back, letter for letter. Add it under Advanced.",
    );
    expect(
      forPeople(`If Sam should be here, look. Invite them with "POST ${at}/invitations".`),
    ).toBe("If Sam should be here, look.");
  });
});

test("whose a name is, is said by a command", () => {
  const people = (body: Record<string, unknown>) =>
    commandOf([request("POST", "/apps/wiki/saml/people", body)]);
  expect(people({ person: "0193", id_there: "{id}", was: ["0194", "0195"] })).toBe(
    "hallkeep saml give-id wiki --person 0193 --id-there ID --was 0194 --was 0195",
  );
  expect(people({ person: "0193", id_there: "{id}" })).toBe(
    "hallkeep saml give-id wiki --person 0193 --id-there ID",
  );
  expect(people({ person: "0193; ls", id_there: "{id}" })).toBeUndefined();
  expect(people({ person: "0193", id_there: "{id}", was: ["$(ls)"] })).toBeUndefined();
  expect(commandOf([request("POST", "/access", { app: "wiki", person: "0193" })])).toBeUndefined();
});
