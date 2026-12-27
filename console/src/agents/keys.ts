import type { Api, Body } from "../api/client.ts";
import type { components } from "../api/schema.ts";

export type KeyMade = components["schemas"]["KeyMade"];
export type KeyToAdd = Body<"post", "/keys">;

/** A key that was made, and what was asked for, so that the same can be asked again. */
export interface Made {
  key: KeyMade;
  asked: KeyToAdd;
}

export const makeKey = async (api: Api, asked: KeyToAdd, once: string): Promise<Made> => {
  const { value } = await api.post("/keys", {}, asked, { once });
  return { key: value, asked };
};

/**
 * Another key in place of one whose secret nobody saw. A new key does not take the old one's place,
 * so the lost one is ended, and first: at no moment do two work. Its id stands in what goes with the
 * making, so that pressing again after a lost answer makes no third.
 */
export const anotherKey = async (api: Api, lost: Made): Promise<Made> => {
  await api.remove("/keys/{key}", { key: lost.key.id });
  return makeKey(api, lost.asked, `another-${lost.key.id}`);
};

/** What an agent's program is started with, as the command line reads it. */
export const pasteLine = (server: string, secret: string): string =>
  `export HALLKEEP_SERVER=${server} HALLKEEP_KEY=${secret}`;
