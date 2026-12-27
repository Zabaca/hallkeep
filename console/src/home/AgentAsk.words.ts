export const words = {
  agent: "The agent",
  asks: "asks:",
  more: (n: number) =>
    n === 1 ? "Its page says 1 more thing." : `Its page says ${n} more things.`,
  /** After the name of whoever made its key. */
  answersFor: "answers for it.",
  atTheMachine: "Its key was made on the server itself.",
  open: (until: string) => `It can be answered until ${until}.`,
  whoAnswers: {
    owner: "An owner answers this.",
    admin: "An admin or an owner answers this.",
  } as Record<string, string>,
  readAndAnswer: "Read and answer",
  read: "Read it",
} as const;
