export const words = {
  what: "A domain that you show to be yours can let people with an address there join without being invited. That counts where you are a customer of an app that takes people who sign up.",
  none: "No domain yet.",
  add: "Add a domain",
  domain: "Domain",
  domainHelp: "As it stands behind the @ of an address, such as lakeside.example.",
  addIt: "Add",
  adding: "Adding…",
  record: (domain: string) => `The record of ${domain}`,
  set: (server: string) =>
    `To show that it is yours, set this TXT record where the domain's DNS is kept, then check. Its value names this server: set it only if ${server} is where you are signed in.`,
  name: "Name of the record",
  value: "Value of the record",
  check: (domain: string) => `Check ${domain} now`,
  checking: "Checking…",
  proven: (when: string) => `Proven. The record was there ${when}.`,
  provenUntil: (when: string) => `Proven until ${when}, unless the record is found again.`,
  notLooked: "Not looked at yet.",
  notProven: "Not proven.",
  looked: (when: string) => `Last looked ${when}.`,
  /** Of one that was on this page and is not in what was read since. */
  gone: (domain: string) =>
    `${domain} is not here any more: somebody else removed it. Nobody new joins by it.`,
  /** Letters that DNS writes in another way, which is how it is to be given. */
  asDns: (written: string) =>
    `This has letters that DNS writes in another way. Add it as ${written}.`,
  found: {
    here: (when: string) => `The record was last there ${when}.`,
    no_record: "There is no TXT record at this name.",
    other_values: "There are TXT records at this name, none with this value.",
    no_answer: "The name servers did not answer.",
  },
  joinsLater: "Nobody new joins until the domain is proven again. Whoever joined by it stays.",
  who: (on: boolean, domain: string, app: string) =>
    `${on ? "Joining is on:" : "Turned on,"} whoever can receive a letter at any address of ${domain} can join, also former staff whose address still works. They are members with no other role here, and get ${app}. Nobody says yes first.${on ? " Turned off, nobody new joins, and whoever joined stays." : ""}`,
  noCustomer:
    "People can join by a domain where you are a customer of an app. You are a customer of none.",
  let: (domain: string) => `Let people at ${domain} join`,
  letting: "Turning it on…",
  stop: (domain: string) => `Stop letting people at ${domain} join`,
  stopping: "Turning it off…",
  remove: (domain: string) => `Remove ${domain}`,
  removing: "Removing…",
  removeTitle: (domain: string) => `Remove ${domain}?`,
  lost: "Its record and its proof. Added again, it has another value.",
  stays: "Whoever joined by it stays. From then on nobody new joins by it.",
  keep: (domain: string) => `Keep ${domain}`,
} as const;
