const persons = (n: number, one: string, many: string) =>
  n === 1 ? `1 person ${one}` : `${n} people ${many}`;

export const words = {
  counting: "Counting whom this touches…",
  notCounted: "How many people this touches could not be counted.",
  nothing: "Nobody has to sign in again or set anything up because of this.",
  no_way: (n: number) =>
    persons(
      n,
      "could not get in any more and would need a recovery.",
      "could not get in any more and would need a recovery.",
    ),
  another_way: (n: number) =>
    persons(
      n,
      "has to set up something else first, such as a passkey.",
      "have to set up something else first, such as a passkey.",
    ),
  second_step: (n: number) =>
    persons(
      n,
      "has no second step and will be asked for one.",
      "have no second step and will be asked for one.",
    ),
  again: (n: number) =>
    persons(
      n,
      "who is signed in now has to sign in again, at once.",
      "who are signed in now have to sign in again, at once.",
    ),
} as const;
