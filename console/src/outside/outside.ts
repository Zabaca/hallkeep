import type { Answer } from "../api/client.ts";
import { theDate } from "../apps/when.ts";
import { words } from "./Outside.words.ts";
import { isComplete } from "./saml.ts";

export type Login = Answer<"get", "/outside-logins/{outside_login}">;
export type Kind = Login["kind"];
/** What is to be done with it next. */
export type Stage = "on" | "missing" | "untried" | "ready";

export const stageOf = (login: Login): Stage => {
  if (login.enabled) return "on";
  const lacks =
    login.kind === "saml" ? !isComplete(login) : login.client_id === null || !login.has_secret;
  if (lacks) return "missing";
  return login.tried_at === null ? "untried" : "ready";
};

const listed = (names: readonly string[]) =>
  names.length < 2
    ? (names[0] ?? "")
    : `${names.slice(0, -1).join(", ")}${words.and}${names.at(-1)}`;

/** The apps to whose customers it is open, in a sentence. */
export const customersOf = (login: Login) => listed(login.customers_of.map((one) => one.title));

export const titlesOn = (logins: readonly Login[]) =>
  listed(logins.filter((one) => one.enabled).map((one) => one.title));

/** The line in Settings. */
export const summary = (logins: readonly Login[]): string => {
  if (logins.length === 0) return words.now.none;
  const on = logins.filter((one) => one.enabled).length;
  return on === 0 ? words.now.off(logins.length) : words.now.on(titlesOn(logins), on > 1);
};

const quoted = (value: string) =>
  /^[A-Za-z0-9._:/=@-]+$/.test(value) ? value : `'${value.replaceAll("'", "'\\''")}'`;

const KINDS = { google: "google", github: "github", open_id: "open-id", saml: "saml" } as const;

/**
 * The command that adds one like it. Its secret and its certificates are in files, which whoever copies this writes.
 */
export const commandOf = (login: Login): string => {
  const said = ["hallkeep", "outside-login", "add", KINDS[login.kind]];
  const give = (flag: string, value: string | null | undefined) => {
    if (value !== null && value !== undefined) said.push(flag, quoted(value));
  };
  give("--issuer", login.issuer);
  give("--title", login.title === words.names[login.kind] ? undefined : login.title);
  give("--only-domain", login.only_domain);
  give("--claim", login.only_with && `${login.only_with.claim}=${login.only_with.is}`);
  if (login.lets_in === "everybody") said.push("--lets-in", "everybody");
  give("--client-id", login.client_id);
  if (login.has_secret) said.push("--secret-file", "FILE");
  give("--sign-in-address", login.saml?.sign_in_address);
  give("--address-attribute", login.saml?.address_attribute);
  give("--name-attribute", login.saml?.name_attribute);
  const certificates = login.saml?.certificates ?? [];
  certificates.forEach((_, at) => {
    said.push("--certificate", certificates.length === 1 ? "FILE" : `FILE${at + 1}`);
  });
  return said.join(" ");
};

/**
 * Another login that leads to the same server. An account there is connected once, so whoever connects it by the one is
 * known by the other no more. By SAML a server has one login, by its name letter for letter, and a second is refused.
 */
export const sameServer = (
  one: { id?: string; kind: Kind },
  logins: readonly Login[],
  issuer: string | null,
): Login | undefined => {
  const ends = one.kind === "saml" ? "" : /\/+$/;
  const named = (said: string | null) => (said ?? "").trim().replace(ends, "");
  const isKnown = one.kind === "google" || one.kind === "github";
  return logins.find(
    (other) =>
      other.id !== one.id &&
      other.kind === one.kind &&
      (isKnown || (named(issuer) !== "" && named(other.issuer) === named(issuer))),
  );
};

const byName = (who: Login["set_up_by"]): string => {
  if (who?.kind === "operator") return words.leads.operator;
  const name = who?.name ?? undefined;
  if (name === undefined) return words.leads.gone;
  return who?.kind === "agent" ? words.leads.agent(name) : name;
};

/**
 * Where it leads, and whose word that is: read before it is turned on and while it is on. An admin may set one up with
 * a harmless name that leads to a server of their own.
 */
export const whereItLeads = (login: Login, mayReadLog: boolean) => {
  const server = {
    label: words.leads.server,
    value: login.issuer ?? words.names[login.kind],
    exact: login.issuer !== null,
  };
  // Where people type their password, which with SAML can be another host than the server's name.
  const signIn = login.saml?.sign_in_address;
  const leads =
    signIn === null || signIn === undefined
      ? [server]
      : [server, { label: words.leads.signIn, value: signIn, exact: true }];
  if (!mayReadLog) return leads;
  const tried =
    login.tried_at === null
      ? []
      : [
          {
            label: words.leads.tried,
            value: words.leads.triedOn(byName(login.tried_by), theDate(login.tried_at)),
          },
        ];
  return [...leads, { label: words.leads.setUp, value: byName(login.set_up_by) }, ...tried];
};

/** What is set of one that is on, which no field shows then: nothing that was set is out of sight. */
export const whatIsSet = (login: Login) =>
  [
    { label: words.one.clientId, value: login.client_id, exact: true },
    { label: words.one.domain, value: login.only_domain, exact: true },
    {
      label: words.one.claim,
      value: login.only_with && `${login.only_with.claim} = ${login.only_with.is}`,
      exact: true,
    },
    {
      label: words.one.letsIn,
      value: login.lets_in === "everybody" ? words.one.anyone : words.one.hereOrInvited,
      exact: false,
    },
  ].flatMap(({ value, ...one }) =>
    value === null || value === undefined ? [] : [{ ...one, value }],
  );

/*
 * Two inputs that are one setting are one field, so that what somebody else saved of either is shown as theirs, and
 * never comes to stand beside what this form had of the other.
 */

/** A claim and what it has to say. Empty when none is asked for. */
export const claimOf = (claim: string, says: string): readonly string[] =>
  claim === "" && says === "" ? [] : [claim, says];

/** Whose accounts count at Google: one domain's, or everybody's, which is said in words that no domain reads like. */
export const domainOf = (domain: string, everybody: boolean): readonly string[] => [
  ...(domain === "" ? [] : [domain]),
  ...(everybody ? [words.one.everybody] : []),
];

export const domainIn = (of: readonly string[]) =>
  of.find((one) => one !== words.one.everybody) ?? "";

/**
 * What the counts of those who are connected leave out, or add to "nothing else": said on the page and before the yes to
 * a removal, in the same words.
 */
export const notCounted = (people: {
  sets_up: number;
  joined_lately: number;
  address_not_said: number;
}) =>
  [
    people.sets_up > 0 && words.off.setsUp(people.sets_up),
    people.joined_lately > 0 && words.off.lately(people.joined_lately),
    people.address_not_said > 0 && words.off.notSaid(people.address_not_said),
  ].filter((line) => line !== false);
