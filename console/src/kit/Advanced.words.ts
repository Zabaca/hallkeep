export const words = {
  title: "Advanced",
  open: "Open",
  close: "Close",
  count: (n: number) => (n === 1 ? "1 setting" : `${n} settings`),
  unusual: (n: number) => (n === 0 ? "all as usual" : `${n} not the usual`),
  marked: "Not the usual",
} as const;
