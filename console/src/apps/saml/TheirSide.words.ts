export const words = {
  summary: (app: string) => `Did ${app} give you a file or a link that describes it?`,
  field: "The file's text, or the link",
  help: (app: string) => `Hallkeep reads from it what ${app} shows, and fills it in above.`,
  read: "Fill in from it",
  reading: "Reading…",
  filled: "Filled in. Look at the addresses: people are sent there, with who they are.",
  nothing: "Paste the file's text or the link first.",
  instead: (app: string) =>
    `Have ${app} ask for emailAddress or persistent, in its own settings, and read its file again.`,
} as const;
