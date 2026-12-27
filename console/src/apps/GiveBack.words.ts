export const words = {
  form: "The address it shows",
  asks: (app: string) =>
    `Does ${app} show you an address to give back (callback URL, redirect URI)?`,
  help: "Paste it here. If it shows none, go on: the first try finds it.",
  add: "Add the address",
  adding: "Adding…",
  none: "Paste the address first, or go on without it.",
  added: (address: string) => `Added. Hallkeep may now send people back to ${address}`,
} as const;
