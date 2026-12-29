export const words = {
  title: (app: string) => `Was somebody in ${app} before?`,
  why: (app: string) =>
    `Whoever was in ${app} under another name keeps what they have there only if Hallkeep says that name.`,
  what: "who has an ID from before",
  list: "Who has the ID that they had before",
  nobody: "Nobody was given one yet",
  give: "This command gives somebody the ID that they have there, letter for letter:",
  told: "It counts only where the app knows people by their name ID, and not by something else that it is told.",
} as const;
