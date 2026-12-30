import type { Body } from "../api/client.ts";
import type { Login } from "./outside.ts";

export type Server = NonNullable<Login["saml"]>;
export type Certificate = Server["certificates"][number];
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

/**
 * A name for the key of each certificate, the same for two that have one key. The API says which those are only in
 * the sentences of its notes, two at a time, by their fingerprints.
 */
const sameKeys = (login: Login, all: readonly Certificate[]) => {
  const keys = new Map(all.map((one) => [one.fingerprint, one.fingerprint]));
  const of = (one: Certificate) => keys.get(one.fingerprint) ?? one.fingerprint;
  for (const note of login.notes.filter((one) => one.code === "same_key")) {
    const [first, ...others] = all.filter((one) => note.detail.includes(one.fingerprint)).map(of);
    if (first === undefined) continue;
    for (const [fingerprint, key] of keys) {
      if (others.includes(key)) keys.set(fingerprint, first);
    }
  }
  return of;
};

/**
 * What is left once this certificate is taken away. A key that may be known goes with every certificate that has it.
 * `isUnsigned` says that no key that the server has signed with stays, though one is there now.
 */
export const afterTaking = (
  login: Login,
  one: Certificate,
  because: "replaced" | "key_may_be_known" | "",
): { isEmpty: boolean; isUnsigned: boolean } => {
  const all = login.saml?.certificates ?? [];
  const keyOf = sameKeys(login, all);
  const goes = (other: Certificate) =>
    other.fingerprint === one.fingerprint ||
    (because === "key_may_be_known" && keyOf(other) === keyOf(one));
  const stays = all.filter((other) => !goes(other));
  const signed = new Set(all.filter((other) => other.last_signed_at !== null).map(keyOf));
  const has = (other: Certificate) => signed.has(keyOf(other));
  const isEmpty = stays.length === 0;
  return { isEmpty, isUnsigned: !isEmpty && signed.size > 0 && !stays.some(has) };
};
