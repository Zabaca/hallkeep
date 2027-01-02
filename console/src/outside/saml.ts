import type { Body } from "../api/client.ts";
import { theDate } from "../apps/when.ts";
import { words } from "./Outside.words.ts";
import type { Login } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";

const { leads } = words;

export type Server = NonNullable<Login["saml"]>;
export type Certificate = Server["certificates"][number];
type Who = NonNullable<Certificate["added_on_word_of"]>;
export type Change = Body<"patch", "/outside-logins/{outside_login}">;

/** Whether all that has to be known of the other server is here. */
export const isComplete = (login: Login): boolean =>
  login.issuer !== null &&
  login.saml !== null &&
  login.saml.sign_in_address !== null &&
  login.saml.certificates.length > 0;

/** `certificates` is all that there are to be, so one that stays is named by its fingerprint. */
const keptOf = (server: Server) => server.certificates.map((one) => one.fingerprint);

export const withOneMore = (server: Server, pem: string): Change => ({
  saml: { certificates: [...keptOf(server), pem.trim()] },
});

export const without = (
  server: Server,
  fingerprint: string,
  because: "replaced" | "key_may_be_known",
): Change => ({
  saml: {
    certificates: keptOf(server).filter((one) => one !== fingerprint),
    taken_because: because,
  },
});

/** The issuer is said once, so it goes only while there is none. */
export const theirs = (
  login: Login,
  said: { issuer: string; signIn: string; certificates: readonly string[] },
): Change => ({
  ...(login.issuer === null ? { issuer: said.issuer.trim() } : {}),
  saml: {
    sign_in_address: said.signIn.trim(),
    certificates: said.certificates.map((one) => one.trim()),
  },
});

/** What whoever turns it on has said, of the login as they read it. */
export interface Said {
  /** The certificates that stay though they did not sign. */
  kept: readonly string[];
  /** They know that the server calls people by their email address. */
  addresses: boolean;
}

export const NOTHING_SAID: Said = { kept: [], addresses: false };

const doubted = (server: Server) =>
  server.certificates.filter((one) => one.in_last_try === "nothing");

/** What the last try shows nothing of comes first. */
export const toRead = (server: Server): Certificate[] => [
  ...doubted(server),
  ...server.certificates.filter((one) => one.in_last_try === "same_key"),
  ...server.certificates.filter((one) => one.in_last_try === "signed"),
];

/** What is still to be said before it can be turned on. */
export const unsaid = (server: Server, said: Said): string | undefined => {
  if (doubted(server).some((one) => !said.kept.includes(one.fingerprint))) {
    return saml.on.sayEach;
  }
  return server.last_try?.name_is_address === true && !said.addresses
    ? saml.on.sayAddresses
    : undefined;
};

/** Only what was asked is sent, so that a tick from before says nothing of what is asked now. */
export const turnsOn = (server: Server, said: Said): Body<"post", typeof TURN_ON> => ({
  kept_certificates: doubted(server)
    .map((one) => one.fingerprint)
    .filter((one) => said.kept.includes(one)),
  ...(server.last_try?.name_is_address === true ? { names_are_addresses: said.addresses } : {}),
});

const TURN_ON = "/outside-logins/{outside_login}/turn-on";

const named = (server: Server, who: Who): string => {
  const one = server.people.find((one) => one.id === who.id);
  if (one === undefined) return saml.on.noAddress(who.name);
  if (one.is_you) return saml.on.you;
  if (one.left_at !== null && one.address === null) return saml.on.nameless(theDate(one.left_at));
  const before = [...one.names_before, ...one.addresses_before];
  const is = saml.on.person(one.name, one.address ?? "");
  const all = before.length === 0 ? is : `${is}${saml.on.before(before.join(", "))}`;
  return one.left_at === null ? all : saml.on.left(all, theDate(one.left_at));
};

/**
 * Who set something: a name alone is whatever somebody calls themselves, so their address stands beside it, and what
 * they were called lately. Of an agent, on whose word.
 */
export const whoSet = (
  server: Server,
  by: Certificate["added_by"],
  word: Certificate["added_on_word_of"],
): string => {
  if (by === null) return leads.gone;
  if (by.kind === "operator") return leads.operator;
  const name = by.name ?? "";
  if (by.kind === "agent") {
    const agent = leads.agent(name);
    return word === null ? agent : saml.on.word(agent, named(server, word));
  }
  return by.id === null ? saml.on.noAddress(name) : named(server, { id: by.id, name });
};

/** Whoever set it, or on whose word an agent did, belongs here no more. What they had a key for they may still have. */
export const isOfWhoLeft = (
  server: Server,
  by: Certificate["added_by"],
  word: Certificate["added_on_word_of"],
): boolean => {
  const id = by?.kind === "person" ? by.id : word?.id;
  return server.people.some((one) => one.id === id && one.left_at !== null);
};

/** A name for the key of a certificate, the same for two that have one key. */
const keyOf = (one: Certificate) => [one.fingerprint, ...one.same_key_as].sort()[0];

/** When it last signed, and before every time when it never did. */
const signedAt = (one: Certificate) =>
  one.last_signed_at === null ? Number.NEGATIVE_INFINITY : Date.parse(one.last_signed_at);

const latest = (all: readonly Certificate[]) => Math.max(...all.map(signedAt));

/**
 * What is left once this certificate is taken away, by the rule that the API has for the owners' way in. A key that may
 * be known goes with every certificate that has it. A key stays as long as one certificate has it, and one of those has
 * to show that it is the server's (`signs_people_in`), with a signature later than those of every key that goes, or
 * the server can still be signing with one of them. That is told of a key that may be known too, though the API takes
 * it away all the same: nobody else is there to say it.
 *
 * `isUnsigned` says that nothing that stays has ever signed, `isOlder` that what goes signed after all that stays last
 * did, and `isUnshown` that it signed since, but not so that it shows anything.
 */
export const afterTaking = (
  login: Login,
  one: Certificate,
  because: "replaced" | "key_may_be_known" | "",
): { isEmpty: boolean; isUnsigned: boolean; isOlder: boolean; isUnshown: boolean } => {
  const all = login.saml?.certificates ?? [];
  const isKnown = because === "key_may_be_known";
  const goes = (other: Certificate) =>
    other.fingerprint === one.fingerprint || (isKnown && keyOf(other) === keyOf(one));
  const keys = new Set(all.filter((other) => !goes(other)).map(keyOf));
  const fine = { isEmpty: false, isUnsigned: false, isOlder: false, isUnshown: false };
  if (keys.size === 0) return { ...fine, isEmpty: true };
  const stays = all.filter((other) => keys.has(keyOf(other)));
  const gone = latest(all.filter((other) => !keys.has(keyOf(other))));
  if (stays.some((other) => other.signs_people_in && signedAt(other) > gone)) return fine;
  if (latest(stays) === Number.NEGATIVE_INFINITY) {
    // Of a login that is off, to which nothing was ever signed, there is nothing to tell yet.
    const hasSigned = latest(all) !== Number.NEGATIVE_INFINITY;
    return { ...fine, isUnsigned: login.enabled || hasSigned };
  }
  const isOlder = gone >= latest(stays);
  return { ...fine, isOlder, isUnshown: !isOlder };
};
