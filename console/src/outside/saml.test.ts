import { describe, expect, test } from "bun:test";
import { commandOf, type Login, stageOf, whereItLeads } from "./outside.ts";
import {
  afterTaking,
  type Certificate,
  isOfWhoLeft,
  NOTHING_SAID,
  type Server,
  theirs,
  toRead,
  turnsOn,
  unsaid,
  whoSet,
  withOneMore,
  without,
} from "./saml.ts";

const certificate = (
  fingerprint: string,
  in_last_try: Certificate["in_last_try"] = null,
): Certificate => ({
  fingerprint,
  ends_at: "2031-02-09T00:00:00Z",
  added_at: "2027-01-10T12:00:00Z",
  added_by: null,
  added_on_word_of: null,
  is_new: true,
  in_last_try,
  same_key_as: [],
  is_authority: false,
  last_signed_at: null,
  signs_people_in: false,
});

const server: Server = {
  our_id: "https://login.example.com/outside/saml/1",
  sign_in_address: "https://sso.northwind.example/sign-in",
  sign_in_host: "sso.northwind.example",
  sign_in_set_at: "2027-01-10T12:00:00Z",
  sign_in_set_by: null,
  sign_in_set_on_word_of: null,
  sign_in_is_new: true,
  last_try: null,
  turned_on_at: null,
  people: [],
  address_attribute: null,
  name_attribute: "cn",
  certificates: [certificate("AA"), certificate("BB")],
};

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

// Refusal R69: whoever turns one on is shown what the last try says nothing for, and says that it stays.
describe("turning a login by SAML on", () => {
  const tried = (is_address: boolean): Server => ({
    ...server,
    certificates: [
      certificate("AA", "signed"),
      certificate("BB", "same_key"),
      certificate("CC", "nothing"),
    ],
    last_try: { by: { id: "1", name: "Robin" }, certificate: "AA", name_is_address: is_address },
  });

  test("asks for a word on each that did not sign, and on names that are addresses", () => {
    expect(toRead(tried(false)).map((one) => one.fingerprint)).toEqual(["CC", "BB", "AA"]);
    const kept = { ...NOTHING_SAID, kept: ["CC"] };
    expect(unsaid(tried(false), NOTHING_SAID)).toContain("each certificate");
    expect(unsaid(tried(false), kept)).toBeUndefined();
    expect(unsaid(tried(true), kept)).toContain("email addresses");
    expect(unsaid(tried(true), { ...kept, addresses: true })).toBeUndefined();
  });

  test("sends a word on what is asked and on nothing else", () => {
    const all = { kept: ["AA", "CC", "gone"], addresses: true };
    expect(turnsOn(tried(false), all)).toEqual({ kept_certificates: ["CC"] });
    expect(turnsOn(tried(true), all)).toEqual({
      kept_certificates: ["CC"],
      names_are_addresses: true,
    });
    expect(turnsOn(tried(true), NOTHING_SAID)).toEqual({
      kept_certificates: [],
      names_are_addresses: false,
    });
  });

  test("says who set something by more than the name that they gave themselves", () => {
    const person = (id: string, is_you: boolean) => ({
      id,
      is_you,
      name: "Robin Vega",
      address: "vera@example.com",
      left_at: null,
      names_before: ["Vera"],
      addresses_before: [],
    });
    const known = { ...server, people: [person("1", false), person("2", true)] };
    const by = (kind: "person" | "agent" | "operator", id: string, name: string) => ({
      kind,
      id,
      name,
    });
    const robin = "Robin Vega (vera@example.com), before that Vera";
    expect(whoSet(known, by("person", "1", "Robin Vega"), null)).toBe(robin);
    expect(whoSet(known, by("person", "2", "Robin Vega"), null)).toBe("you");
    expect(whoSet(known, by("person", "3", "Ana"), null)).toContain('"Ana", whose address');
    const word = { id: "1", name: "Robin Vega" };
    expect(whoSet(known, by("agent", "9", "watcher"), word)).toBe(
      `the agent watcher, on the word of ${robin}`,
    );
    expect(whoSet(known, null, null)).toContain("audit log");
  });

  test("says of whoever left that they did, and that they may have a key", () => {
    const person = (id: string, name: string, address: string | null, left_at: string | null) => ({
      id,
      name,
      address,
      left_at,
      is_you: false,
      names_before: [],
      addresses_before: [],
    });
    const at = "2025-01-10T12:00:00Z";
    const people = [
      person("1", "Mal Lory", "mal@example.com", at),
      person("2", "somebody who left", null, at),
      person("3", "Robin Vega", "robin@example.com", null),
    ];
    const known = { ...server, people };
    const by = (kind: "person" | "agent", id: string, name: string) => ({ kind, id, name });
    const mal = by("person", "1", "Mal Lory");
    const watcher = by("agent", "9", "watcher");
    const left = "Mal Lory (mal@example.com), who left on 10 January 2025";
    expect(whoSet(known, mal, null)).toBe(left);
    expect(whoSet(known, watcher, { id: "1", name: "Mal Lory" })).toBe(
      `the agent watcher, on the word of ${left}`,
    );
    const nameless = whoSet(known, by("person", "2", "somebody who left"), null);
    expect(nameless).toBe(
      "somebody who left on 10 January 2025 and whose name was taken out since",
    );
    expect(isOfWhoLeft(known, mal, null)).toBe(true);
    expect(isOfWhoLeft(known, watcher, { id: "2", name: "somebody who left" })).toBe(true);
    expect(isOfWhoLeft(known, watcher, { id: "3", name: "Robin Vega" })).toBe(false);
    expect(isOfWhoLeft(known, by("person", "3", "Robin Vega"), null)).toBe(false);
    expect(isOfWhoLeft(known, null, null)).toBe(false);
  });
});

describe("what is left when a certificate goes", () => {
  const last = (name: string, at: string) => ({
    ...certificate(name),
    last_signed_at: at,
    signs_people_in: true,
  });
  /** An admin's own try was the last that it signed. */
  const tried = (name: string, at: string) => ({ ...last(name, at), signs_people_in: false });
  const signed = last("AA", "2027-01-10T12:00:00Z");
  const of = (certificates: Certificate[], twins: string[] = []) => {
    const others = (one: string) => twins.filter((other) => other !== one);
    const all = certificates.map((one) => ({
      ...one,
      same_key_as: twins.includes(one.fingerprint) ? others(one.fingerprint) : [],
    }));
    const saml = { ...server, certificates: all };
    return { login: login({ saml }), of: (n: number) => all[n] as Certificate };
  };
  const fine = { isEmpty: false, isUnsigned: false, isOlder: false, isUnshown: false };
  const unsigned = { ...fine, isUnsigned: true };
  const older = { ...fine, isOlder: true };
  const unshown = { ...fine, isUnshown: true };

  test("where only one that never signed stays, nobody may come in by it", () => {
    const two = of([signed, certificate("BB")]);
    expect(afterTaking(two.login, two.of(0), "replaced")).toEqual(unsigned);
    expect(afterTaking(two.login, two.of(1), "replaced")).toEqual(fine);
  });

  test("one with the key that signed takes the server's answers", () => {
    const two = of([signed, certificate("BB")], ["AA", "BB"]);
    expect(afterTaking(two.login, two.of(0), "")).toEqual(fine);
    expect(afterTaking(two.login, two.of(0), "replaced")).toEqual(fine);
    expect(afterTaking(two.login, two.of(0), "key_may_be_known")).toEqual({
      ...fine,
      isEmpty: true,
    });
  });

  test("with a key that may be known every certificate that has it goes", () => {
    const all = [signed, certificate("BB"), certificate("CC"), certificate("DD")];
    const four = of(all, ["AA", "BB", "CC"]);
    expect(afterTaking(four.login, four.of(2), "key_may_be_known")).toEqual(unsigned);
    expect(afterTaking(four.login, four.of(2), "replaced")).toEqual(fine);
    expect(afterTaking(four.login, four.of(3), "key_may_be_known")).toEqual(fine);
  });

  test("one that signed before the one that goes does not count", () => {
    for (const before of ["2026-03-16T12:00:00Z", "2027-01-09T12:00:00Z"]) {
      const two = of([signed, last("BB", before)]);
      expect(afterTaking(two.login, two.of(0), "")).toEqual(older);
      expect(afterTaking(two.login, two.of(0), "replaced")).toEqual(older);
      expect(afterTaking(two.login, two.of(0), "key_may_be_known")).toEqual(older);
      // The usual change: the old one goes, and the new one signed after it.
      expect(afterTaking(two.login, two.of(1), "replaced")).toEqual(fine);
    }
    const even = of([signed, last("BB", signed.last_signed_at)]);
    expect(afterTaking(even.login, even.of(0), "replaced")).toEqual(older);
  });

  test("what a certificate with the same key signed counts for the key", () => {
    const old = last("CC", "2026-03-16T12:00:00Z");
    const three = of([signed, certificate("BB"), old], ["AA", "BB"]);
    expect(afterTaking(three.login, three.of(0), "replaced")).toEqual(fine);
    expect(afterTaking(three.login, three.of(2), "replaced")).toEqual(fine);
  });

  test("where nothing ever signed, it is said of a login that is on", () => {
    const two = of([certificate("AA"), certificate("BB")]);
    expect(afterTaking(two.login, two.of(0), "replaced")).toEqual(fine);
    const on = { ...two.login, enabled: true };
    expect(afterTaking(on, two.of(0), "replaced")).toEqual(unsigned);
  });

  test("an admin's own try shows nothing for what stays", () => {
    const newer = of([signed, tried("BB", "2027-01-11T12:00:00Z")]);
    expect(afterTaking(newer.login, newer.of(0), "replaced")).toEqual(unshown);
    expect(afterTaking(newer.login, newer.of(0), "key_may_be_known")).toEqual(unshown);
    const before = of([signed, tried("BB", "2027-01-09T12:00:00Z")]);
    expect(afterTaking(before.login, before.of(0), "replaced")).toEqual(older);
    // What goes counts by its signature, whoever's try it was.
    const swapped = of([tried("AA", "2027-01-10T12:00:00Z"), last("BB", "2027-01-09T12:00:00Z")]);
    expect(afterTaking(swapped.login, swapped.of(0), "replaced")).toEqual(older);
  });
});
