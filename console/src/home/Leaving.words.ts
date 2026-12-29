export const words = {
  title: "Leaving",
  unread: "Who leaves soon could not be read.",
  /** After their name. The moment begins with "today" or "on". */
  leaves: (when: string) => `leaves ${when}.`,
  held: (when: string) => `was to leave ${when} and is the only owner, so they stayed.`,
  wasOwner: (when: string, by: string) =>
    `left ${when}, on the date that ${by} set. They were an owner by then, and ${by} was not.`,
  somebody: "whoever set it",
} as const;
