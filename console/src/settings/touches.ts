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
  now: Counts;
  then: Counts;
  signed_in: {
    people: number;
    /** Whose session would not do any more; the three after it say why. */
    again: number;
    too_long: number;
    away_too_long: number;
    proved_too_little: number;
  };
}

export type Worse = "no_way" | "another_way" | "second_step" | "again";

/** What gets worse, each with how many people it is, the gravest first. */
export const worse = ({ now, then, signed_in }: Touches): [Worse, number][] => {
  const all: [Worse, number][] = [
    ["no_way", then.no_way - now.no_way],
    ["another_way", then.another_way - now.another_way],
    ["second_step", then.second_step - now.second_step],
    ["again", signed_in.again],
  ];
  return all.filter(([, people]) => people > 0);
};
