export const words = {
  form: "The organization's names",
  title: "What people call it",
  titleHelp: "What people read, on the sign-in page too.",
  name: "Short name",
  nameHelp: "In the address of this console, and in commands and files.",
  effect: {
    title: (title: string) => `People read "${title}" from now on, on the sign-in page too.`,
    name: (name: string) =>
      `The address of this console changes to end in /${name}. Links, files and commands that use the old name no longer find it.`,
  },
  now: (title: string, name: string) => `${title}, ${name}`,
} as const;
