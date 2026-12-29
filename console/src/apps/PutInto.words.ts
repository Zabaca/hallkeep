export const words = {
  open: (app: string) => `Open that page of ${app}`,
  list: (app: string) => `What to put into ${app}`,
  optional: "Optional",
  gone: "The secret, which is not shown again",
  above: "The client secret, which stands above",
  notYet: "Not there yet",
  show: (field: string) => `Show ${field}`,
  file: (field: string) => `Save ${field} as a file`,
  tried: (app: string, version: string | null) =>
    version === null
      ? `Signing in to ${app} this way was tried.`
      : `Signing in this way was tried with ${app} ${version}.`,
  read: (app: string) =>
    `This is from the documentation of ${app}. Nobody has tried to sign in with it yet.`,
} as const;
