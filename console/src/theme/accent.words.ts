export const words = {
  unreadable: {
    code: "colour_not_read",
    title: "That is not a colour Hallkeep can read",
    detail: "Without the colour's own values it cannot work out which text stays readable on it.",
    fix: "Write it as #rrggbb, for example #1f6f5c. rgb(), hsl() and oklch() work too.",
  },
  seeThrough: {
    code: "colour_see_through",
    title: "That colour is see-through",
    detail: "What shows behind it changes with the page, so no text on it can be promised.",
    fix: "Give the colour without its transparency.",
  },
} as const;
