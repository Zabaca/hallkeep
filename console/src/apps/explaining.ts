/*
 * What of an explanation is offered as a button, and what of its words are for a person.
 */

import type { components } from "../api/schema.ts";

type Request = components["schemas"]["RequestToSend"];

/**
 * A change that the console makes with one press. Only what gives back what was meant to work: an
 * address of the app, access to somebody, or the app turned on again. A new secret, fewer checks or
 * changed rules are said in words, and made by hand where each says who loses what.
 */
export type Safe =
  | { kind: "address"; field: "redirect_addresses" | "logout_addresses"; wanted: string[] }
  | { kind: "access"; app: string; person: string }
  | { kind: "on" };

const isStrings = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((one) => typeof one === "string");

export const safeOf = (requests: readonly Request[]): Safe | undefined => {
  const [only, ...more] = requests;
  if (only === undefined || more.length > 0 || only.fill_in.length > 0) return undefined;
  const body = (only.body ?? {}) as Record<string, unknown>;
  const names = Object.keys(body);
  if (only.method === "POST" && only.path.endsWith("/access")) {
    const { app, person } = body as { app?: unknown; person?: unknown };
    return typeof app === "string" && typeof person === "string"
      ? { kind: "access", app, person }
      : undefined;
  }
  if (only.method !== "PATCH" || !/\/apps\/[^/]+$/.test(only.path) || names.length !== 1) {
    return undefined;
  }
  if (body["enabled"] === true) return { kind: "on" };
  const oidc = body["oidc"];
  if (typeof oidc !== "object" || oidc === null || Object.keys(oidc).length !== 1) return undefined;
  for (const field of ["redirect_addresses", "logout_addresses"] as const) {
    const wanted = (oidc as Record<string, unknown>)[field];
    if (isStrings(wanted)) return { kind: "address", field, wanted };
  }
  return undefined;
};

/** A sentence that tells a program what to send. */
const forPrograms = /\/api\/v1|"(GET|POST|PATCH|DELETE) /;

/**
 * The fix without what is said to a program. `then` is said in the place of the first such sentence,
 * and what follows it, which is about the same request.
 */
export const forPeople = (detail: string, then?: string): string => {
  const sentences = detail.split(/(?<=\.)\s+(?=[A-Z"])/);
  const at = sentences.findIndex((one) => forPrograms.test(one));
  if (at === -1) return detail;
  if (then !== undefined) return [...sentences.slice(0, at), then].join(" ");
  return sentences.filter((one) => !forPrograms.test(one)).join(" ");
};

/** The command that says whose a name at an app with SAML is. The console has no form for that. */
export const commandOf = (requests: readonly Request[]): string | undefined => {
  const [only] = requests;
  const app = only?.path.match(/\/apps\/([^/]+)\/saml\/people$/)?.[1];
  if (only?.method !== "POST" || app === undefined) return undefined;
  const { person, was = [] } = (only.body ?? {}) as { person?: unknown; was?: unknown };
  if (typeof person !== "string" || !isStrings(was)) return undefined;
  // Short names and ids of ours. Anything else would be read by a shell in its own way.
  if (![app, person, ...was].every((one) => /^[a-z0-9][a-z0-9-]*$/.test(one))) return undefined;
  const had = was.map((one) => ` --was ${one}`).join("");
  return `hallkeep saml give-id ${app} --person ${person} --id-there ID${had}`;
};
