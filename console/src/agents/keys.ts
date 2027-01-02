import type { Api, Body } from "../api/client.ts";
import type { components } from "../api/schema.ts";
import { ProblemError } from "../lib/problem.ts";
import type { ForMaker } from "../save/unseen.ts";
import { words } from "./Key.words.ts";

export type KeyMade = components["schemas"]["KeyMade"];
export type KeyToAdd = Body<"post", "/keys">;

/** A key that was made, and what was asked for, so that the same can be asked again. */
export interface Made {
  key: KeyMade;
  asked: KeyToAdd;
  /** Of the keys that were to end with the making: whether they did. */
  old?: "ended" | "kept" | undefined;
}

export const makeKey = async (
  api: Api,
  forMaker: ForMaker,
  asked: KeyToAdd,
  once: string,
): Promise<Made> => {
  const { value } = await api.post("/keys", {}, asked, { once });
  const key = forMaker(value, "secret", { agent: value.agent.id, key: value.id });
  return { key, asked };
};

/**
 * The new keys that were made on this page's form since the console was loaded. Whatever each was made
 * to do, it was made for an agent that had others.
 */
export const madeInPlace = new Set<string>();

/**
 * The keys that the new one takes the place of, ended at once. Never a failure: the new one is made,
 * and its secret must be shown whatever becomes of this.
 */
export const endAll = async (api: Api, keys: readonly string[]): Promise<"ended" | "kept"> => {
  try {
    for (const key of keys) await api.remove("/keys/{key}", { key });
    return "ended";
  } catch {
    return "kept";
  }
};

/**
 * Another key in place of one whose secret nobody saw. A new key does not take the old one's place,
 * so the lost one is ended, and first: at no moment do two work. Its id stands in what goes with the
 * making, so that pressing again after a lost answer makes no third.
 */
export const anotherKey = async (api: Api, forMaker: ForMaker, lost: Made): Promise<Made> => {
  await api.remove("/keys/{key}", { key: lost.key.id });
  try {
    return await makeKey(api, forMaker, lost.asked, `another-${lost.key.id}`);
  } catch (thrown) {
    // The API says that nothing was changed, which is true of the making alone.
    if (thrown instanceof ProblemError && thrown.problem.code === "sign_in_again") {
      throw new ProblemError({ ...thrown.problem, ...words.notYet });
    }
    throw thrown;
  }
};

/** What an agent's program is started with, as the command line reads it. */
export const pasteLine = (server: string, secret: string): string =>
  `export HALLKEEP_SERVER=${server} HALLKEEP_KEY=${secret}`;
