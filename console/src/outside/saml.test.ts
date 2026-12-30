import { describe, expect, test } from "bun:test";
import { commandOf, type Login, stageOf, whereItLeads } from "./outside.ts";
import { afterTaking, theirs, withOneMore, without } from "./saml.ts";

// Only what these tests read is here, of a certificate and of the server.
type Server = NonNullable<Login["saml"]>;
type Certificate = Server["certificates"][number];

const certificate = (fingerprint: string) =>
  ({
    fingerprint,
    ends_at: "2031-02-09T00:00:00Z",
    added_at: "2027-01-10T12:00:00Z",
    last_signed_at: null,
  }) as Certificate;

const server = {
  our_id: "https://login.example.com/outside/saml/1",
  sign_in_address: "https://sso.northwind.example/sign-in",
  sign_in_host: "sso.northwind.example",
  sign_in_set_at: "2027-01-10T12:00:00Z",
  address_attribute: null,
  name_attribute: "cn",
  certificates: [certificate("AA"), certificate("BB")],
} as Server;

const login = (changed: Partial<Login> = {}): Login =>
  ({
    kind: "saml",
    title: "Northwind",
    enabled: false,
    client_id: null,
    has_secret: false,
    issuer: "https://sso.northwind.example/metadata",
    saml: server,
    lets_in: "here_or_invited",
    only_domain: null,
    only_with: null,
    tried_at: null,
    set_up_by: null,
    tried_by: null,
    ...changed,
  }) as Login;

describe("a login by SAML", () => {
  test("is not complete while one of the three is missing", () => {
    expect(stageOf(login())).toBe("untried");
    expect(stageOf(login({ tried_at: "2027-01-10T12:00:00Z" }))).toBe("ready");
    for (const lacks of [
      { issuer: null },
      { saml: { ...server, sign_in_address: null } },
      { saml: { ...server, certificates: [] } },
    ]) {
      expect(stageOf(login(lacks))).toBe("missing");
    }
  });

  test("keeps the certificates that are there by their fingerprints", () => {
    expect(withOneMore(server, " PEM\n")).toEqual({
      saml: { certificates: ["AA", "BB", "PEM"] },
    });
    expect(without(server, "AA", "replaced")).toEqual({
      saml: { certificates: ["BB"], taken_because: "replaced" },
    });
  });

  test("says what its server calls itself only once", () => {
    const said = { issuer: " it ", signIn: " https://a.example ", certificates: ["PEM\n"] };
    const saml = { sign_in_address: "https://a.example", certificates: ["PEM"] };
    expect(theirs(login({ issuer: null }), said)).toEqual({ issuer: "it", saml });
    expect(theirs(login(), said)).toEqual({ saml });
  });

  test("shows where people type their password, and is made again by a command", () => {
    expect(whereItLeads(login(), false).map((one) => one.value)).toEqual([
      "https://sso.northwind.example/metadata",
      "https://sso.northwind.example/sign-in",
    ]);
    expect(commandOf(login())).toBe(
      "hallkeep outside-login add saml --issuer https://sso.northwind.example/metadata " +
        "--title Northwind --sign-in-address https://sso.northwind.example/sign-in " +
        "--name-attribute cn --certificate FILE1 --certificate FILE2",
    );
  });
});

describe("what is left when a certificate goes", () => {
  const signed = { ...certificate("AA"), last_signed_at: "2027-01-10T12:00:00Z" };
  const twins = (one: string, other: string) => ({
    code: "same_key",
    detail: `The certificates ${one} and ${other} have one key, so whoever has it comes in by either.`,
    fix: "",
  });
  const of = (certificates: Certificate[], notes: Login["notes"] = []) =>
    login({ saml: { ...server, certificates }, notes });
  const unsigned = { isEmpty: false, isUnsigned: true };
  const fine = { isEmpty: false, isUnsigned: false };

  test("where only one that never signed stays, nobody may come in by it", () => {
    const two = of([signed, certificate("BB")]);
    expect(afterTaking(two, signed, "replaced")).toEqual(unsigned);
    expect(afterTaking(two, certificate("BB"), "replaced")).toEqual(fine);
  });

  test("one with the key that signed takes the server's answers", () => {
    const two = of([signed, certificate("BB")], [twins("AA", "BB")]);
    expect(afterTaking(two, signed, "")).toEqual(fine);
    expect(afterTaking(two, signed, "replaced")).toEqual(fine);
    expect(afterTaking(two, signed, "key_may_be_known")).toEqual({
      isEmpty: true,
      isUnsigned: false,
    });
  });

  test("with a key that may be known every certificate that has it goes", () => {
    const [bb, cc, dd] = [certificate("BB"), certificate("CC"), certificate("DD")];
    const four = of([signed, bb, cc, dd], [twins("BB", "CC"), twins("AA", "BB")]);
    expect(afterTaking(four, cc, "key_may_be_known")).toEqual(unsigned);
    expect(afterTaking(four, cc, "replaced")).toEqual(fine);
    expect(afterTaking(four, dd, "key_may_be_known")).toEqual(fine);
  });
});
