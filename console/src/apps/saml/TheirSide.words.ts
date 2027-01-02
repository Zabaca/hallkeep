export const words = {
  summary: (app: string) => `Did ${app} give you a file or a link that describes it?`,
  field: "The file's text, or the link",
  help: (app: string) => `Hallkeep reads from it what ${app} shows, and fills it in above.`,
  read: "Fill in from it",
  reading: "Reading…",
  filled: "Filled in. Look at the addresses: people are sent there, with who they are.",
  nothing: "Paste the file's text or the link first.",
  webPage: "This is a web page, and not the metadata.",
  certificate: "This is a certificate, and not the metadata.",
  privateKey: "This is a private key, and not the metadata. Hallkeep has not sent it anywhere.",
  bare: "This is a certificate or a private key without its first and last line, and not the metadata. Hallkeep has not sent it anywhere.",
  json: "This is JSON, and not the metadata.",
  noLink: "This is neither a link nor the text of a file.",
  aLink: "A link begins with https://, or has a dot in the name of its server.",
  whereIs:
    "Paste the file or the link that the app's settings for signing in call its metadata, or type the values here yourself.",
  linksWebPage: "The link gives a web page, such as a page to sign in, and not the metadata.",
  openSignedIn: "Open the link yourself, signed in to the app, and paste the file's text.",
  instead: (app: string) =>
    `Have ${app} ask for emailAddress or persistent, in its own settings, and read its file again.`,
} as const;
