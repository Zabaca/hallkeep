const listed = (all: readonly string[], last = "or") =>
  all.length < 2 ? all.join("") : `${all.slice(0, -1).join(", ")} ${last} ${all.at(-1)}`;

/** Who can sign up to an app by themselves. */
export const words = {
  kind: "Signing up",
  change: "See and change who can sign up",
  backTo: (app: string) => `Back to ${app}`,
  nobody: "Nobody can sign up by themselves.",
  anybody: "Anybody with an email address can sign up by themselves.",
  only: (domains: readonly string[]) =>
    `Whoever has an address at ${listed(domains)} can sign up by themselves.`,
  now: "As it is now",
  once: "Once people can sign up",
  who: "Who can sign up",
  what: "What they get",
  flood: "If very many come at once",
  goesInto: (into: string, own: string) =>
    `They belong to ${into}, which is made for them, and not to ${own}.`,
  own: "Each makes an organization of their own and owns it.",
  takes: (app: string, roles: readonly string[]) =>
    `Whoever signs up owns their organization, and can give themselves every role that the app has.${roles.length === 0 ? "" : ` In ${app} these are: ${listed(roles, "and")}.`} So no role may open anything of another customer, or of yours. Your own people are those of your organization’s id.`,
  atOnce: (app: string) => `${app} opens to them at once.`,
  afterYes: (app: string) => `${app} opens to them once somebody there says yes.`,
  invited: "Whoever is invited there gets in all the same.",
  floods: (app: string) =>
    `Each of them is sent a letter with six digits first. When a great many letters go out that nobody answers, as when a script asks for them, nobody new can sign up to ${app} for a while. Whoever has it already signs in as always.`,
  ended:
    "That includes people whose membership here you ended: they can come as somebody new, with nothing of what they had.",
  waiting: (n: number, into: string) =>
    `${n === 1 ? "1 person has" : `${n} people have`} signed up and ${n === 1 ? "waits" : "wait"} for a yes in ${into}.`,
  form: "Who can sign up",
  labels: {
    owner: "Who owns the organization that is made for them",
    domains: "Only addresses at these domains",
    waits: "New people wait for a yes",
    own: "Each makes an organization of their own",
    keeps_apart: "This app keeps its customers apart by “organization”",
  },
  where: "Where they go",
  one: "All go into one organization",
  help: {
    owner: "They get a letter with an invitation, and look after everybody who signs up.",
    domains:
      "What stands after the @, such as northwind.example. Each is meant exactly, and nothing below it. With none, every address counts.",
    own: "For an app whose customers are companies or teams. Nobody waits for a yes.",
    one: "For an app that people use by themselves. Somebody looks after all of them.",
    oneAgain: "Whoever has made an organization of their own keeps it.",
    keeps_apart:
      "Your word on the app. If it does not, whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had.",
    waits:
      "They belong there, and the app stays shut to them until somebody there gives them access.",
  },
  opensToAll: "Once this is saved, anybody with an email address can sign up by themselves.",
  begin: "Let people sign up",
  beginning: "Letting people sign up…",
  save: "Save",
  saving: "Saving…",
  stop: "Let nobody new sign up",
  stopping: "Stopping it…",
  stopped:
    "This stops new people and touches nobody who has signed up. Turned on again, people go into the same organization as before.",
  stoppedOwn:
    "This stops new people and touches nobody who has signed up. To turn it on again you say once more that the app keeps its customers apart.",
  meanwhile: {
    code: "changed_meanwhile",
    detail: "",
    begun: "Somebody else has let people sign up meanwhile. Nothing of yours was saved.",
    ended:
      "Somebody else has stopped people from signing up meanwhile. Nothing of yours was saved.",
    fix: "What is so now stands above. Look at it before you go on.",
  },
} as const;
