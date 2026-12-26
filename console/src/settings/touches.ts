/*
 * Whom a change of the sign-in rules would touch: `POST …/rules/touches` with what is to change,
 * which changes nothing. The shape is that of ticket "for-the-console-3"; once the API's
 * description has it, these types give way to those of `schema.ts`.
 */

/** Every member stands in one of the four. */
interface Counts {
  /** Has what the rules want. */
  ready: number;
  /** Gets in, and is asked to set up a second step first. */
  second_step: number;
  /** Gets in, and has to set up something else first, such as a passkey. */
  another_way: number;
  /** Nothing that they have helps: they need a recovery. */
  no_way: number;
}

export interface Touches {
  people: number;
  /** Who joined or came back within the last week: in `people`, and in none of the counts. */
  joined_lately: number;
  now: Counts;
  then: Counts;
  /** How many stand lower then than now, by where they end. */
  worse: Pick<Counts, "second_step" | "another_way" | "no_way">;
}

export type Worse = keyof Touches["worse"];

/** What gets worse, each with how many people it is, the gravest first. */
export const worse = (of: Touches): [Worse, number][] =>
  (["no_way", "another_way", "second_step"] as const)
    .map((where): [Worse, number] => [where, of.worse[where]])
    .filter(([, people]) => people > 0);
