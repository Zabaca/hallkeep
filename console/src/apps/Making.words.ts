const unasked = (app: string) =>
  `the server of ${app} makes new organizations and invites whoever it names as their owner, without asking you. It takes a key that names this app, with the role admin.`;

export const words = {
  heading: "Its customers",
  what: "whether it makes customers without asking",
  off: (app: string) => `Before the server of ${app} makes a customer, a person here is asked.`,
  /** What a press would do, said before it. */
  would: (app: string) => `Let it, and from then on ${unasked(app)}`,
  on: (app: string) => `T${unasked(app).slice(1)}`,
  let: "Let it make customers without asking",
  letting: "Letting it…",
  stop: "Ask a person again",
  stopping: "Changing…",
} as const;
