export const words = {
  can: "What you can do",
  jobs: "Do",
  log: "In the log",
  about: (name: string) => `What happened about ${name}`,
  aboutBoth: (name: string, app: string) => `What happened about ${name} and ${app}`,
  byAbout: (who: string, app: string) => `What ${who} did about ${app}`,
  goTo: (title: string) => `Go to ${title}`,
  more: (title: string, n: number) => `${title}: the first ${n}. Type more to find others`,
} as const;
