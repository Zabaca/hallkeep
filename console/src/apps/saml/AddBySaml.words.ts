export const words = {
  title: (app: string) => `Add ${app}`,
  first: "Before you start",
  there: (app: string) => `1. Put these into ${app}`,
  here: (app: string) => `2. Add ${app} here`,
  after: (app: string) => `3. Once ${app} is added here`,
  until: (app: string) =>
    `Until ${app} is added here, step 2, every sign-in from it is refused: test, confirm or require nothing there before. If it shows its own values only once it has these, save them and do step 2 at once.`,
  access: (app: string) =>
    `Give access to whoever tries it first: until somebody may open ${app}, every sign-in from it fails.`,
  form: (app: string) => `The new ${app}`,
  submit: (app: string) => `Add ${app}`,
  kept: (app: string) => `What you type here is kept while you are in ${app}.`,
  example: (find: string, example: string) => `${find} Such as ${example}.`,
  usual: (usual: string) => `Left empty, it is ${usual}.`,
  name: "What it is called",
  launch: "Where people open it",
  launchHelp: (app: string) =>
    `Where “my apps” leads for ${app}. Left empty, Hallkeep fills in what it knows.`,
  labels: { title: "What it is called", launch: "Where people open it", who: "Who can use it" },
} as const;
