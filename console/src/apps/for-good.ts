import type { components } from "../api/schema.ts";
import { words } from "./App.words.ts";

export type ForGood = components["schemas"]["GoneForGood"];

/** The kinds of it that there are, as the API takes them back from whoever has read them. */
export const kindsOf = (goes: ForGood): string =>
  Object.entries(goes)
    .filter(([, much]) => much !== 0 && much !== false)
    .map(([kind]) => kind)
    .join(",");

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
