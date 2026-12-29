/** Words that more than one page of people says. */
export const words = {
  roles: {
    member: "Member",
    auditor: "Auditor",
    helper: "Helper",
    admin: "Admin",
    owner: "Owner",
  },
  /** A moment, after "Left", "started" and the like. */
  thisDay: "today",
  onDay: (day: string) => `on ${day}`,
  today: (time: string) => `today at ${time}`,
  yesterday: (time: string) => `yesterday at ${time}`,
  on: (day: string, time: string) => `on ${day} at ${time}`,
  list: (all: readonly string[]) =>
    all.length < 2 ? all.join("") : `${all.slice(0, -1).join(", ")} and ${all.at(-1)}`,
  andMore: (n: string, more: boolean) => (more ? `${n}, and more` : n),
} as const;
