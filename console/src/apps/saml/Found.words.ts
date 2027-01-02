export const words = {
  field: "Its metadata: the link, or the text of the file",
  help: "Hallkeep reads the two values below from it. No metadata? Type them: the app shows them beside its settings for signing in.",
  read: "Read it",
  reading: "Reading…",
  openIt: "Open the link yourself and paste what is there, or type the two values below.",
  pasted: "what you pasted",
  from: (where: string) => `Read from ${where}.`,
  nothing: "Nothing is saved yet.",
  id: (id: string) => `It calls itself ${id}.`,
  sent: (addresses: readonly string[]) =>
    addresses.length === 1
      ? `People are sent to ${addresses[0]}, with who they are. Look at this address: is it your app?`
      : `People are sent to one of ${addresses.length} addresses, with who they are. Look at them below: are they all your app?`,
  naming: (from: string) =>
    from === "permanent_id"
      ? "It asks for an ID that never changes."
      : "It takes an email address.",
  anyName: "It takes any kind of name.",
  instead:
    "Have the app ask for emailAddress or persistent, in its own settings, and read it again. If it cannot be told to, there is a setting for that under Advanced.",
  signs:
    "It says that it signs its requests. Hallkeep does not check that unless you say so under Advanced.",
  ours: "This is Hallkeep's own. The app has one like it: that one belongs here.",
} as const;
