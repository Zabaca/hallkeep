import type { Answer, Body } from "../api/client.ts";
import { inASentence, theDate } from "../apps/when.ts";
import { words as time } from "../lib/time.words.ts";
import { words } from "./Outside.words.ts";
import type { Login } from "./outside.ts";
import { certificateIn } from "./pasted.ts";
import { words as saml } from "./Saml.words.ts";

const { leads } = words;
const { certificates } = saml;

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
  saml: { certificates: [...keptOf(server), certificateIn(pem)] },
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

type InMetadata = Answer<"post", "/outside-logins/metadata">["certificates"][number];

/**
 * What becomes of the certificates when metadata is saved. None goes: that is asked about at the certificate itself,
 * with the reason. One whose key others may have is not taken anew, and stays where the login has it.
 */
export const fromMetadata = (login: Login, read: readonly InMetadata[]) => {
  const has = login.saml?.certificates.map((one) => one.fingerprint) ?? [];
  const isHere = (one: InMetadata) => has.includes(one.fingerprint);
  const fresh = read.filter((one) => !isHere(one) && !one.key_may_be_known);
  const names = (all: readonly { fingerprint: string }[]) => all.map((one) => one.fingerprint);
  const known = names(
    [...read, ...(login.saml?.certificates ?? [])].filter((one) => one.key_may_be_known),
  );
  return {
    /** What the login then has of those in there. */
    taken: read.filter((one) => isHere(one) || !one.key_may_be_known),
    leftOut: names(read.filter((one) => !isHere(one) && one.key_may_be_known)),
    /** Here, though others may have the key, whether it is in there or not. */
    stillThere: has.filter((one) => known.includes(one)),
    /** Here, and not in there, with nothing said of its key. */
    notNamed: has.filter((one) => !names(read).includes(one) && !known.includes(one)),
    /** What is sent: what stays by its fingerprint, and the new ones whole. */
    all: [...has, ...fresh.map((one) => one.pem)],
  };
};

export type Others = NonNullable<Login["key_still_at"]>;

/** Of those, where one of the certificates is there yet, each as its login now is. */
export const stillAt = (others: Others, logins: readonly Login[]): Others =>
  others.flatMap((one) => {
    const now = logins.find(({ id }) => id === one.id);
    const has = now?.saml?.certificates.some((it) => one.certificates.includes(it.fingerprint));
    return now && has ? [{ ...one, title: now.title, enabled: now.enabled }] : [];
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

const isAfter = (one: string, other: string) => Date.parse(one) > Date.parse(other);

/** When any of them last signed. */
const latest = (all: readonly Certificate[]): string | undefined =>
  all
    .flatMap((one) => one.last_signed_at ?? [])
    .reduce<string | undefined>(
      (last, at) => (last === undefined || isAfter(at, last) ? at : last),
      undefined,
    );

/** Why a certificate goes, and nothing while that is not said. */
export type Why = "" | "replaced" | "key_may_be_known";

/**
 * What is left once this certificate is taken away, by the rule that the API has for the owners' way in. A key that may
 * be known goes with every certificate that has it. A key stays as long as one certificate has it, and one of those has
 * to show that it is the server's (`signs_people_in`), with a signature later than those of every key that goes, or
 * the server can still be signing with one of them. That is told of a key that may be known too, though the API takes
 * it away all the same: nobody else is there to say it.
 *
 * `unsigned` says that nothing that stays has ever signed, `older` that what goes signed after all that stays last did,
 * and `unshown` that it signed since, but not so that it shows anything. `gone` and `stays` are when each last signed.
 */
export const afterTaking = (
  login: Login,
  one: Certificate,
  because: Why,
): {
  is: "fine" | "empty" | "unsigned" | "older" | "unshown";
  gone?: string | undefined;
  stays?: string | undefined;
} => {
  const all = login.saml?.certificates ?? [];
  const isKnown = because === "key_may_be_known";
  const goes = (other: Certificate) =>
    other.fingerprint === one.fingerprint || (isKnown && keyOf(other) === keyOf(one));
  const keys = new Set(all.filter((other) => !goes(other)).map(keyOf));
  if (keys.size === 0) return { is: "empty" };
  const stays = latest(all.filter((other) => keys.has(keyOf(other))));
  const gone = latest(all.filter((other) => !keys.has(keyOf(other))));
  const shown = latest(all.filter((other) => keys.has(keyOf(other)) && other.signs_people_in));
  if (shown !== undefined && (gone === undefined || isAfter(shown, gone))) return { is: "fine" };
  if (stays === undefined) {
    // Of a login that is off, to which nothing was ever signed, there is nothing to tell yet.
    return { is: login.enabled || gone !== undefined ? "unsigned" : "fine" };
  }
  const isUnshown = gone === undefined || isAfter(stays, gone);
  return { is: isUnshown ? "unshown" : "older", gone, stays };
};

/**
 * What is to be known before a certificate goes, by why it goes. Of a key that somebody else may have, no sentence may
 * keep anybody from taking it away, so each begins with that.
 */
export const warningOf = (
  login: Login,
  one: Certificate,
  because: Why,
  ownerAdds: boolean,
): string | undefined => {
  const isKnown = because === "key_may_be_known";
  const { is, gone, stays } = afterTaking(login, one, because);
  if (is === "empty" && login.enabled) return certificates.offFirst;
  const last = (at: string | undefined) => (at === undefined ? undefined : inASentence(at));
  const said = {
    fine: undefined,
    empty: ownerAdds ? certificates.onlyOwnerAdds : undefined,
    unsigned: certificates.staysUnsigned,
    older: certificates.staysOlder(last(gone) ?? "", last(stays) ?? ""),
    unshown: `${certificates.staysUnshown(last(gone), last(stays) ?? "")} ${isKnown ? certificates.tryAfter : certificates.tryBefore}`,
  }[is];
  return said !== undefined && isKnown ? `${certificates.allTheSame} ${said}` : said;
};

/**
 * Those of which somebody said that others may have the key, where another one is about to go for that reason. Whoever
 * followed the link from another login may have meant one of these, and a key that is said to be known is out for good.
 */
export const markedInstead = (server: Server, one: Certificate, because: Why): string[] =>
  because !== "key_may_be_known" || one.key_may_be_known
    ? []
    : server.certificates.filter((other) => other.key_may_be_known).map((it) => it.fingerprint);

/** A certificate's last day, by the clock that the API and the sign-in pages go by. */
export const lastDay = (at: string, now = new Date()): string => {
  const [moment, zone] = [new Date(at), { timeZone: "UTC" }];
  const isThisYear = moment.getUTCFullYear() === now.getUTCFullYear();
  return new Intl.DateTimeFormat(time.locale, {
    ...zone,
    day: "numeric",
    month: "long",
    ...(isThisYear ? {} : { year: "numeric" }),
  }).format(moment);
};
