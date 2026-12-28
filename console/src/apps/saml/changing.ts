/*
 * An app with SAML that is there: its connection as the fields hold it, what is sent of a change, and how a
 * change reads as corrections.
 */

import type { Answer } from "../../api/client.ts";
import { words as shown } from "./BySaml.words.ts";
import { words } from "./Change.words.ts";
import {
  certificatesOf,
  type Fields,
  keptAttribute,
  type Naming,
  numbersOf,
  toSend,
  usual,
} from "./to-send.ts";

export type Saml = NonNullable<Answer<"get", "/apps/{app}">["saml"]>;
type Read = Answer<"post", "/saml/metadata">;

/** `certificates` are those that are new, in PEM. The app says of those that it has only the fingerprint. */
export type Held = Fields & { kept: readonly string[] };

export const heldOf = (saml: Saml): Held => ({
  id: saml.id,
  addresses: saml.addresses.map((one) => one.address),
  numbers: numbersOf(saml.addresses),
  naming: saml.naming.from as Naming,
  attributes: saml.attributes.map((one) => keptAttribute(one.name, one.from)),
  signed: saml.signed,
  checks: saml.checks_requests,
  certificates: "",
  anyway: saml.answers_anyway,
  kept: saml.certificates,
});

/** What of a connection is sent. What was not changed is left out, and so are the rare parts of a name. */
export const changeOf = (saml: Saml, changes: Partial<Held>) => {
  const held = heldOf(saml);
  const all = { ...held, ...changes };
  const whole = toSend(all);
  const has = (...names: (keyof Held)[]) =>
    names.some((name) => JSON.stringify(held[name]) !== JSON.stringify(all[name]));
  return {
    ...(has("id") ? { id: whole.id } : {}),
    ...(has("addresses", "numbers") ? { addresses: whole.addresses } : {}),
    // The kind of name goes with it.
    ...(has("naming") ? { naming: { from: all.naming } } : {}),
    ...(has("attributes") ? { attributes: whole.attributes } : {}),
    ...(has("signed") ? { signed: all.signed } : {}),
    ...(has("checks") ? { checks_requests: all.checks } : {}),
    ...(has("kept", "certificates")
      ? { certificates: [...all.kept, ...certificatesOf(all.certificates)] }
      : {}),
    ...(has("anyway") ? { answers_anyway: all.anyway } : {}),
  };
};

/** What the app says of itself now, over what the fields hold. What it does not say stays. */
export const readOver = (said: Read, now: Held): Partial<Held> => ({
  id: said.id,
  ...(said.addresses.length === 0
    ? {}
    : { addresses: said.addresses.map((one) => one.address), numbers: numbersOf(said.addresses) }),
  // With a note the kind of name is Hallkeep's guess, and another one makes everybody somebody else.
  ...(said.notes.length === 0 ? { naming: said.naming.from as Naming } : {}),
  ...(said.certificates.length === 0
    ? {}
    : {
        kept: now.kept.filter((one) => said.certificates.some((its) => its.fingerprint === one)),
        certificates: said.certificates
          .filter((one) => !now.kept.includes(one.fingerprint))
          .map((one) => one.pem.trim())
          .join("\n"),
      }),
});

/** How many are not as usual, of those that are under Advanced alone. */
export const unusualIn = (saml: Saml): number =>
  [
    saml.attributes.map((one) => keptAttribute(one.name, one.from)).join("\n") !==
      usual.attributes.join("\n"),
    saml.signed !== usual.signed,
    saml.checks_requests,
    saml.answers_anyway,
  ].filter(Boolean).length;

export interface Differs {
  id: keyof typeof words.effects;
  label: string;
  was: string;
  is: string;
}

/** What is another than it was, each as the page says it. */
export const differs = (was: Saml, is: Saml): Differs[] => {
  const list = (all: readonly string[]) => (all.length === 0 ? shown.nothing : all.join(", "));
  const yes = (one: boolean) => (one ? shown.yes : shown.no);
  const each: [Differs["id"], string, (of: Saml) => string][] = [
    ["id", shown.id, (of) => of.id],
    [
      "addresses",
      shown.address,
      (of) =>
        list(
          of.addresses.map((one) =>
            one.number === null ? one.address : words.numbered(one.address, one.number),
          ),
        ),
    ],
    ["naming", shown.name, (of) => shown.names(of.naming.from, of.naming.format)],
    [
      "attributes",
      shown.attributes,
      (of) => list(of.attributes.map((one) => shown.told(one.name, one.from))),
    ],
    ["signed", shown.signed, (of) => shown.parts(of.signed)],
    ["checks", shown.checks, (of) => yes(of.checks_requests)],
    ["certificates", shown.certificate, (of) => list(of.certificates)],
    ["anyway", shown.anyway, (of) => yes(of.answers_anyway)],
  ];
  return each
    .map(([id, label, say]) => ({ id, label, was: say(was), is: say(is) }))
    .filter((one) => one.was !== one.is);
};
