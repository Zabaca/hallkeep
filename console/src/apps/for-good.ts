import type { components } from "../api/schema.ts";
import { words } from "./App.words.ts";

export type ForGood = components["schemas"]["GoneForGood"];

/** A kind that the API begins to tell does not build until it is said here. */
const said: { [Kind in keyof ForGood]: (much: ForGood[Kind]) => string | false } = {
  ids: (n) => n > 0 && words.remove.ids(n),
  saml: (goes) => goes && words.remove.saml,
  accounts: (n) => n > 0 && words.remove.accounts(n),
};

/** What goes with an app and nobody can make again, each kind in a sentence. */
export const forGood = ({ ids, saml, accounts }: ForGood): string[] =>
  [said.ids(ids), said.saml(saml), said.accounts(accounts)].filter((one) => one !== false);
