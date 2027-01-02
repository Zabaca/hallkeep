import { describe, expect, test } from "bun:test";
import { commandOf, type Login, stageOf, whereItLeads } from "./outside.ts";
import {
  afterTaking,
  type Certificate,
  fromMetadata,
  isOfWhoLeft,
  lastDay,
  markedInstead,
  NOTHING_SAID,
  type Server,
  stillAt,
  theirs,
  toRead,
  turnsOn,
  unsaid,
  warningOf,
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
  key_may_be_known: false,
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
    const pem = "-----BEGIN CERTIFICATE-----\nMAUwAwIBAQ==\n-----END CERTIFICATE-----";
    expect(withOneMore(server, ` ${pem}\n`)).toEqual({
      saml: { certificates: ["AA", "BB", pem] },
    });
    // Nothing else is ever sent as one, a private key least of all.
    expect(() => withOneMore(server, "-----BEGIN PRIVATE KEY-----")).toThrow("private key");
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
test("whoever takes another one than the marked one away for its key is told so", () => {
  const marked = { ...certificate("BB"), key_may_be_known: true };
  const it = { ...server, certificates: [certificate("AA"), marked] };
  expect(markedInstead(it, certificate("AA"), "key_may_be_known")).toEqual(["BB"]);
  expect(markedInstead(it, certificate("AA"), "replaced")).toEqual([]);
  expect(markedInstead(it, certificate("AA"), "")).toEqual([]);
  expect(markedInstead(it, marked, "key_may_be_known")).toEqual([]);
  expect(markedInstead(server, certificate("AA"), "key_may_be_known")).toEqual([]);
});

test("saving metadata takes no certificate away, and takes none anew whose key others may have", () => {
  const read = (fingerprint: string, key_may_be_known = false) => ({
    fingerprint,
    pem: `pem of ${fingerprint}`,
    ends_at: "2031-02-09T00:00:00Z",
    key_may_be_known,
  });
  const of = (...all: ReturnType<typeof read>[]) => {
    const { taken, ...rest } = fromMetadata(login({ saml: server }), all);
    return { ...rest, taken: taken.map((one) => one.fingerprint) };
  };
  expect(of(read("AA", true), read("CC", true), read("DD"))).toEqual({
    taken: ["AA", "DD"],
    leftOut: ["CC"],
    stillThere: ["AA"],
    notNamed: ["BB"],
    all: ["AA", "BB", "pem of DD"],
  });
  expect(of(read("BB"), read("DD")).all).toEqual(["AA", "BB", "pem of DD"]);
  expect(of(read("CC", true))).toMatchObject({ taken: [], leftOut: ["CC"], all: ["AA", "BB"] });
  expect(fromMetadata(login({ saml: null }), [read("DD")]).all).toEqual(["pem of DD"]);
});

test("one that stays though its server does not name it is said with its key when others may have that", () => {
  const marked = { ...certificate("BB"), key_may_be_known: true };
  const it = { ...server, certificates: [certificate("AA"), marked, certificate("CC")] };
  const named = { fingerprint: "DD", pem: "", ends_at: "", key_may_be_known: false };
  const found = fromMetadata(login({ saml: it }), [named]);
  expect(found.stillThere).toEqual(["BB"]);
  expect(found.notNamed).toEqual(["AA", "CC"]);
});

test("another login is named for as long as it has a certificate with that key", () => {
  const at = (id: string, title: string, ...certificates: string[]) => ({
    id,
    title,
    enabled: true,
    certificates,
  });
  const others = [at("1", "Dentists", "AA", "ZZ"), at("2", "Labs", "BB"), at("3", "Gone", "AA")];
  const now = (id: string, ...has: string[]) =>
    login({
      id,
      title: `Now ${id}`,
      enabled: false,
      saml: { ...server, certificates: has.map((one) => certificate(one)) },
    });
  expect(stillAt(others, [now("1", "CC", "AA"), now("2", "AA")])).toEqual([
    { ...at("1", "Now 1", "AA", "ZZ"), enabled: false },
  ]);
  expect(stillAt(others, [now("2", "BB"), login({ id: "1", saml: null })])).toHaveLength(1);
});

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
  const [fine, unsigned, older, unshown] = ["fine", "unsigned", "older", "unshown"] as const;
  const after = (...asked: Parameters<typeof afterTaking>) => afterTaking(...asked).is;

  test("where only one that never signed stays, nobody may come in by it", () => {
    const two = of([signed, certificate("BB")]);
    expect(after(two.login, two.of(0), "replaced")).toBe(unsigned);
    expect(after(two.login, two.of(1), "replaced")).toBe(fine);
  });

  test("one with the key that signed takes the server's answers", () => {
    const two = of([signed, certificate("BB")], ["AA", "BB"]);
    expect(after(two.login, two.of(0), "")).toBe(fine);
    expect(after(two.login, two.of(0), "replaced")).toBe(fine);
    expect(after(two.login, two.of(0), "key_may_be_known")).toBe("empty");
  });

  test("with a key that may be known every certificate that has it goes", () => {
    const all = [signed, certificate("BB"), certificate("CC"), certificate("DD")];
    const four = of(all, ["AA", "BB", "CC"]);
    expect(after(four.login, four.of(2), "key_may_be_known")).toBe(unsigned);
    expect(after(four.login, four.of(2), "replaced")).toBe(fine);
    expect(after(four.login, four.of(3), "key_may_be_known")).toBe(fine);
  });

  test("one that signed before the one that goes does not count", () => {
    for (const before of ["2026-03-16T12:00:00Z", "2027-01-09T12:00:00Z"]) {
      const two = of([signed, last("BB", before)]);
      expect(after(two.login, two.of(0), "")).toBe(older);
      expect(after(two.login, two.of(0), "replaced")).toBe(older);
      expect(after(two.login, two.of(0), "key_may_be_known")).toBe(older);
      // The usual change: the old one goes, and the new one signed after it.
      expect(after(two.login, two.of(1), "replaced")).toBe(fine);
    }
    const even = of([signed, last("BB", signed.last_signed_at)]);
    expect(after(even.login, even.of(0), "replaced")).toBe(older);
  });

  test("what a certificate with the same key signed counts for the key", () => {
    const old = last("CC", "2026-03-16T12:00:00Z");
    const three = of([signed, certificate("BB"), old], ["AA", "BB"]);
    expect(after(three.login, three.of(0), "replaced")).toBe(fine);
    expect(after(three.login, three.of(2), "replaced")).toBe(fine);
  });

  test("where nothing ever signed, it is said of a login that is on", () => {
    const two = of([certificate("AA"), certificate("BB")]);
    expect(after(two.login, two.of(0), "replaced")).toBe(fine);
    const on = { ...two.login, enabled: true };
    expect(after(on, two.of(0), "replaced")).toBe(unsigned);
  });

  test("an admin's own try shows nothing for what stays", () => {
    const newer = of([signed, tried("BB", "2027-01-11T12:00:00Z")]);
    expect(after(newer.login, newer.of(0), "replaced")).toBe(unshown);
    expect(after(newer.login, newer.of(0), "key_may_be_known")).toBe(unshown);
    const before = of([signed, tried("BB", "2027-01-09T12:00:00Z")]);
    expect(after(before.login, before.of(0), "replaced")).toBe(older);
    // What goes counts by its signature, whoever's try it was.
    const swapped = of([tried("AA", "2027-01-10T12:00:00Z"), last("BB", "2027-01-09T12:00:00Z")]);
    expect(after(swapped.login, swapped.of(0), "replaced")).toBe(older);
  });

  test("the days of both are said, whichever is later", () => {
    const now = "2027-01-10T12:00:00Z";
    const two = of([
      signed,
      last("BB", "2026-03-16T12:00:00Z"),
      last("CC", "2026-02-01T12:00:00Z"),
    ]);
    expect(afterTaking(two.login, two.of(0), "replaced")).toEqual({
      is: "older",
      gone: now,
      stays: "2026-03-16T12:00:00Z",
    });
    const said = warningOf(two.login, two.of(0), "replaced", false) ?? "";
    expect(said).toMatch(
      /This one last signed on .*10 January.*what stays last signed on .*16 March/,
    );
  });

  // Whoever takes a key away that leaked is told what comes of it, and never to leave it.
  test("of a key that somebody else may have, each warning begins with taking it away", () => {
    const known = "key_may_be_known";
    const cases = [
      of([signed, certificate("BB")]),
      of([signed, last("BB", "2026-03-16T12:00:00Z")]),
      of([signed, tried("BB", "2027-01-11T12:00:00Z")]),
      of([signed]),
    ];
    for (const one of cases) {
      const said = warningOf(one.login, one.of(0), known, true);
      expect(said).toStartWith("Take it away all the same. ");
      expect(said).not.toContain("before this one goes");
      const replaced = warningOf(one.login, one.of(0), "replaced", true);
      expect(replaced).toBeDefined();
      expect(replaced).not.toContain("all the same");
    }
    // Nothing is left to say where the new one is what people come in by.
    const done = of([last("ZZ", "2026-03-16T12:00:00Z"), signed]);
    expect(warningOf(done.login, done.of(0), known, true)).toBeUndefined();
  });

  test("a login that is on is turned off before the last key goes", () => {
    const two = of([signed, certificate("BB")], ["AA", "BB"]);
    const on = { ...two.login, enabled: true };
    expect(warningOf(on, two.of(0), "key_may_be_known", false)).toContain("turn the login off now");
    expect(warningOf(two.login, two.of(0), "key_may_be_known", false)).toBeUndefined();
  });

  test("whose try it was is said of what stays, also where the one that goes never signed", () => {
    const two = of([certificate("AA"), tried("BB", "2027-01-11T12:00:00Z")]);
    const said = warningOf(two.login, two.of(0), "replaced", false);
    expect(said).toContain("This one never signed anything");
    expect(said).toContain("in a try by somebody who is no owner");
    expect(said).toContain("before this one goes");
  });

  test("its last day is the same wherever it is read", () => {
    const at = new Date("2027-01-10T12:00:00Z");
    expect(lastDay("2027-02-09T00:30:00Z", at)).toBe("9 February");
    expect(lastDay("2027-02-09T23:30:00Z", at)).toBe("9 February");
    expect(lastDay("2028-01-01T00:30:00Z", at)).toBe("1 January 2028");
  });
});
