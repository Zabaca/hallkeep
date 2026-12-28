const persons = (n: number, one: string, many: string) =>
  n === 1 ? `1 person ${one}` : `${n} people ${many}`;

export const words = {
  counting: "Counting whom this touches…",
  notCounted: "How many people this touches could not be counted.",
  again: "Count again",
  nothing: "Nobody has to set anything up because of this.",
  nothingCounted: "Of those counted, nobody has to set anything up because of this.",
  joined: (n: number) =>
    persons(
      n,
      "who joined in the last seven days is not counted here.",
      "who joined in the last seven days are not counted here.",
    ),
  notSaid: (n: number) =>
    persons(
      n,
      "has not said yet that their address is theirs, so this cannot be told for them.",
      "have not said yet that their addresses are theirs, so this cannot be told for them.",
    ),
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
} as const;
