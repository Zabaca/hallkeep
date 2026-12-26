export const words = {
  title: "The proxy in front of it",
  step: (n: number) => `${n}. Set up the proxy in front of it`,
  which: "Which proxy do you have?",
  none: "Caddy takes the least to set up, if there is none yet.",
  change: (app: string) =>
    `In the file, change wiki:3000 to where the proxy reaches ${app}, hallkeep:8080 to where it reaches Hallkeep, and the certificate.`,
  key: "Give the proxy its key as the variable HALLKEEP_PROXY_KEY.",
  only: (app: string) =>
    `Let nothing but the proxy reach ${app}: whoever gets to it another way can say who they are.`,
  file: (file: string) => `The configuration (${file})`,
  copy: "configuration",
  noFile: "The configuration could not be loaded. Load the page again.",
  keyLabel: "proxy key",
  keyName: "Proxy key",
  kept: "Shown only when it was made",
  newKey: "Make a new proxy key",
  confirm: {
    title: (app: string) => `Make a new proxy key for ${app}?`,
    old: "The key that the proxy has now stops working at once.",
    closed: (app: string) => `Nobody reaches ${app} until the proxy has the new one.`,
    yes: "Yes, make a new key",
    busy: "Making it…",
    no: "Keep the one it has",
  },
} as const;
