export const words = {
  can: "What you can do",
  jobs: "Do",
  goTo: (title: string) => `Go to ${title}`,
  entries: "What happened",
  people: "People",
  apps: "Apps",
  groups: "Groups",
  more: (title: string, n: number) => `${title}: the first ${n}. Type more to find others`,
} as const;
