export const words = {
  lately: "in the last 10 minutes",
  today: (at: string) => `today around ${at}`,
  yesterday: (at: string) => `yesterday around ${at}`,
  on: (day: string, at: string) => `on ${day} around ${at}`,
} as const;
