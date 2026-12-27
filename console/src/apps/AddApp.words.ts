export const words = {
  kind: "App",
  title: "Add an app",
  form: "The new app",
  name: "What is it called?",
  address: "Its address",
  addressHelp: "Where you open it, such as https://grafana.example.com.",
  hostHelp: "Where people open it, such as wiki.example.com.",
  sso: {
    legend: "Does it have a setting for single sign-on, SSO or OpenID?",
    yes: "Yes",
    no: "No, it has none",
    unsure: "I am not sure",
    unsureNote:
      "Look in the app's settings, often under Authentication or Security, for Single sign-on, SSO, OAuth or OpenID Connect. Or search its documentation for “OpenID”. Then choose Yes or No.",
    noNote:
      "Then the proxy in front of it, such as nginx or Caddy, asks Hallkeep who may come in. You get its configuration on the next page.",
  },
  who: "Who can use it?",
  me: (name: string) => `Me, ${name}`,
  whoHelp: "You can let more people in later.",
  submit: "Add the app",
  busy: "Adding…",
  taken: "Another app is called this already. Give it another name.",
  noName: "Say what the app is called.",
  noAddress: "Say where the app is.",
  notSure: "Choose Yes or No first.",
  labels: {
    title: "What it is called",
    address: "Its address",
    sso: "Single sign-on",
    who: "Who can use it",
  },
} as const;
