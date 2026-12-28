import type { components } from "../api/schema.ts";
import { words } from "./App.words.ts";

export type ForGood = components["schemas"]["GoneForGood"];

/** What goes with an app and nobody can make again, each kind in a sentence. */
export const forGood = ({ ids, saml, accounts, accounts_known, ...more }: ForGood): string[] => {
  // A kind that the API begins to tell does not build until it is said here.
  more satisfies Record<string, never>;
  return [
    ...(ids > 0 ? [words.remove.ids(ids)] : []),
    ...(saml ? [words.remove.saml] : []),
    ...(accounts > 0 ? [words.remove.accounts(accounts, accounts_known)] : []),
  ];
};
