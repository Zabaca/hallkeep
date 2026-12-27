import type { components } from "../api/schema.ts";

/*
 * Whom a change of the sign-in rules would touch: `POST …/rules/touches` with what is to change,
 * which changes nothing.
 */

export type Touches = components["schemas"]["RulesTouches"];
export type Worse = keyof Touches["worse"];

/** What gets worse, each with how many people it is, the gravest first. */
export const worse = (of: Touches): [Worse, number][] =>
  (["no_way", "another_way", "second_step"] as const)
    .map((where): [Worse, number] => [where, of.worse[where]])
    .filter(([, people]) => people > 0);
