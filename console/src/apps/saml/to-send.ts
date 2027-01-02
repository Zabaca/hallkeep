/*
 * What the fields for an app with SAML hold, and what is sent of them. A field is a word, a tick or a list of
 * words, so that what was typed can be kept while somebody is in the app.
 */

import { ProblemError } from "../../lib/problem.ts";
import { placeOf, withScheme } from "../address.ts";
import { words } from "./Fields.words.ts";

const missing = (field: string, title: string) =>
  new ProblemError({ code: "value_missing", title, detail: "", field });
const wrong = (field: string, title: string) =>
  new ProblemError({ code: "value_wrong", title, detail: "", field });

export type Naming = "address" | "permanent_id";

export type Fields = {
  id: string;
  addresses: readonly string[];
  /** What the app's metadata calls some of them by: `3 https://notes.example.com/saml`. */
  numbers: readonly string[];
  naming: Naming;
  /** Each as `email=address`: what the app calls it, and what it is filled from. */
  attributes: readonly string[];
  signed: string;
  checks: boolean;
  /** In PEM, one after the other. */
  certificates: string;
  anyway: boolean;
};

/**
 * As usual an app is told somebody's address and name, too: some refuse an answer that says nothing more
 * than who it is.
 */
export const usual: Fields = {
  id: "",
  addresses: [""],
  numbers: [],
  naming: "address",
  attributes: ["email=address", "name=name"],
  signed: "both",
  checks: false,
  certificates: "",
  anyway: false,
};

/** An app's word for something can have the sign in it; what it is filled from has not. */
export const attributeOf = (kept: string): { name: string; from: string } => {
  const at = kept.lastIndexOf("=");
  return { name: kept.slice(0, at), from: kept.slice(at + 1) };
};
export const keptAttribute = (name: string, from: string): string => `${name}=${from}`;

export const numberOf = (numbers: readonly string[], address: string): number | undefined => {
  const found = numbers.find((one) => one.slice(one.indexOf(" ") + 1) === address.trim());
  return found === undefined ? undefined : Number(found.slice(0, found.indexOf(" ")));
};

/** As they are kept. Most apps give none. */
export const numbersOf = (all: readonly { address: string; number: number | null }[]): string[] =>
  all.flatMap((one) => (one.number === null ? [] : [`${one.number} ${one.address}`]));

/** Each with its first and its last line. What is something else goes along, so that the API says what it is. */
export const certificatesOf = (pasted: string): string[] =>
  pasted
    .split(/(?<=-----END CERTIFICATE-----)/)
    .map((one) => one.trim())
    .filter((one) => one !== "");

const namings = {
  address: { format: "email", from: "address" },
  permanent_id: { format: "persistent", from: "permanent_id" },
} as const;

/** The kinds of name that people can be given here. */
const MADE = ["email", "unspecified", "persistent"];

/** Whether an app asks for a kind that is made here. With `unspecified` it takes any, and that is no choice. */
const asksForOne = (kinds: readonly string[]): boolean => {
  const first = kinds.find((one) => MADE.includes(one));
  return first === "email" || first === "persistent";
};

/** Where the first kind that is made here is `unspecified`, the app takes whichever it is given. */
export const takesAny = (kinds: readonly string[]): boolean =>
  kinds.find((one) => MADE.includes(one)) === "unspecified";

/** What an app says of itself, in the fields. What it does not say is left out, and stays as it was. */
export const readFrom = (said: {
  id: string;
  addresses: readonly { address: string; number: number | null }[];
  certificates: readonly { pem: string }[];
  naming: { from: string };
  name_formats: readonly string[];
}): Partial<Pick<Fields, "id" | "addresses" | "numbers" | "naming" | "certificates">> => ({
  id: said.id,
  ...(said.addresses.length === 0
    ? {}
    : {
        addresses: said.addresses.map((one) => one.address),
        numbers: numbersOf(said.addresses),
      }),
  // Where it asks for none, the API says what Hallkeep would take, and not the app.
  ...(asksForOne(said.name_formats)
    ? { naming: said.naming.from === "permanent_id" ? "permanent_id" : "address" }
    : {}),
  ...(said.certificates.length === 0
    ? {}
    : { certificates: said.certificates.map((one) => one.pem.trim()).join("\n") }),
});

const FROM_A_FILE = ["id", "addresses", "numbers", "naming", "certificates"] as const;

/** What a file put into the fields, each as it put it. */
export type FromFile = Partial<Pick<Fields, (typeof FROM_A_FILE)[number]>>;

/**
 * What the next file puts into the fields. What the one before put there and this one does not say is as
 * usual again. What was set by hand stays.
 */
export const readAfter = (
  now: Fields,
  before: FromFile,
  said: Parameters<typeof readFrom>[0],
): { put: FromFile; from: FromFile } => {
  const read: FromFile = readFrom(said);
  const put: [string, unknown][] = [];
  const from: [string, unknown][] = [];
  const same = (one: unknown, other: unknown) => JSON.stringify(one) === JSON.stringify(other);
  for (const name of FROM_A_FILE) {
    const itsOwn = before[name] !== undefined && same(before[name], now[name]);
    if (read[name] !== undefined) {
      put.push([name, read[name]]);
      // What stood there already, and no file had put it there, is still theirs.
      if (itsOwn || !same(read[name], now[name])) from.push([name, read[name]]);
    } else if (itsOwn) put.push([name, usual[name]]);
  }
  return { put: Object.fromEntries(put), from: Object.fromEntries(from) };
};

/** The connection as the API takes it. What is left empty is said at its field. */
export const toSend = (fields: Fields) => {
  const id = fields.id.trim();
  if (id === "") throw missing("saml.id", words.noId);
  const addresses = fields.addresses.map((one, at) => {
    if (one.trim() === "") throw missing(`saml.addresses[${at}]`, words.noAddress);
    const address = withScheme(one);
    // Said before anything is sent, and in plainer words than the API has for it.
    const url = placeOf(address) === undefined ? undefined : new URL(address);
    const not =
      url === undefined
        ? words.notWhole
        : address.includes("#")
          ? words.fragment
          : url.username !== "" || url.password !== ""
            ? words.named
            : undefined;
    if (not !== undefined) throw wrong(`saml.addresses[${at}]`, not);
    const number = numberOf(fields.numbers, address);
    return number === undefined ? { address } : { address, number };
  });
  const told = new Set<string>();
  const attributes = fields.attributes.map((one, at) => {
    const { name, from } = attributeOf(one);
    const its = name.trim();
    if (its === "") throw missing(`saml.attributes[${at}]`, words.noAttribute);
    if (told.has(its)) throw wrong(`saml.attributes[${at}]`, words.twice);
    told.add(its);
    return { name: its, from };
  });
  return {
    id,
    addresses,
    naming: namings[fields.naming],
    attributes,
    signed: fields.signed,
    // They count for nothing else.
    ...(fields.checks
      ? { checks_requests: true, certificates: certificatesOf(fields.certificates) }
      : {}),
    ...(fields.anyway ? { answers_anyway: true } : {}),
  };
};

/** How many of those under Advanced are not as usual. */
export const unusualOf = (fields: Fields): number =>
  [
    fields.attributes.join("\n") !== usual.attributes.join("\n"),
    fields.signed !== usual.signed,
    fields.checks,
    fields.anyway,
  ].filter(Boolean).length;

/**
 * Whether what stands in a field is Hallkeep's own: an app shows its values beside ours, and people take the
 * one for the other.
 */
export const isOurs = (
  typed: string,
  ours: { id: string; metadata_address: string; sign_in_address: string } | undefined,
): boolean => {
  if (ours === undefined) return false;
  const text = typed.trim();
  const same = [ours.id, ours.metadata_address, ours.sign_in_address].includes(text);
  // The whole file: it says of itself what it calls itself.
  return same || (text.startsWith("<") && text.includes(`entityID="${ours.id}"`));
};
