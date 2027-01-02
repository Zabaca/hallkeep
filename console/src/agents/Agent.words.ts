export const words = {
  kind: "Agent",
  did: "What it did",
  nothingYet: "Nothing yet. What it does with its key stands here.",
  all: "All that it did",
  may: "What it may do",
  does: {
    nothing: "It can do nothing at the moment.",
    reads: "Reads everything, and changes nothing.",
    recovers: "Reads everything, and can start a recovery for somebody who is locked out.",
    changes: "Changes everything but who is an owner.",
    all: "Changes everything, also who is an owner.",
  },
  /** What became of what it asked for, after the line of the asking. */
  asked: {
    waits: () => "Still waiting",
    approved: (who: string) => `${who} said yes`,
    refused: (who: string) => `${who} said no`,
    expired: () => "Nobody answered in time",
    outdated: () => "It could not be done any more as it was asked",
    agent_gone: () => "It was dropped",
    already: "It was so already",
    somebody: "Somebody",
    you: "You",
  },
  /** The apps stand after it, each by itself: an app's title is not Hallkeep's to say. */
  apps: "It changes only these apps:",
  rest: "It reads all the rest.",
  noApps:
    "The apps that it was to change are gone, so it changes none. It reads what its role reads.",
  waits: "What is risky waits until a person says yes.",
  noWait: "Waiting for a yes is turned off, so it does most risky things at once.",
  noWaitChange: "Change it in Settings",
  lessened:
    "Its key does less than its role, because whoever made it may do less than before. A new key gets the role back.",
  why: {
    ended: "It has no key that works: each has run out or was ended. Make it a new one.",
    /** After the name of whoever made it. */
    maker:
      "made its key and may not do this any more, or has left. Make a new key: it then acts on your word.",
    askAdmin: "An admin can make it a new key.",
  },
  used: (when: string) => `Last used ${when}.`,
  never: (keys: number) =>
    keys > 1 ? "Its keys have not been used yet." : "The key it has now has not been used yet.",
  ends: (date: string) => `Its key works until ${date}.`,
  soon: (date: string) => `Its key works until ${date}. Make a new one before then.`,
  several: (n: number) => `It has ${n} keys that work.`,
  newestSoon: (date: string) =>
    `The newest of them works until ${date}. Make a new one before then.`,
  newKey: "Make a new key",
  keys: "Its keys",
  held: (n: number) => (n === 1 ? "1 key" : `${n} keys`),
  /** A key is told from the others by when it was made, to the minute. */
  key: (when: string, newest: boolean) => `Key made ${when}${newest ? ", the newest" : ""}`,
  keyLine: {
    does: (what: string) => what,
    ends: (date: string) => `works until ${date}`,
    used: (when: string) => `last used ${when}`,
    never: "never used",
    by: "Made by",
    operator: "Made on the server itself.",
    apps: "For these apps alone:",
    everyApp: "For every app.",
    gone: "The apps that it was for are gone, so it changes none.",
  },
  end: {
    title: "End this agent",
    detail: "Its keys stop at once. What it changed stays as it is, and the audit log keeps it.",
    trigger: (name: string) => `End ${name}`,
    ask: (name: string) => `End ${name} for good?`,
    own: (n: number) =>
      n === 0
        ? "No key of it works now. It ends all the same, and stays ended."
        : n === 1
          ? "The key that works now stops."
          : `The ${n} keys that work now stop.`,
    other: (name: string, n: number) =>
      n === 1
        ? `The key of the agent ${name}, which was made with one of these, stops too.`
        : `${n} keys of the agent ${name}, which were made with one of these, stop too.`,
    requests: (n: number) =>
      n === 1
        ? "The one request that it made and nobody has answered is dropped."
        : `The ${n} requests that it made and nobody has answered are dropped.`,
    whatever: "Whatever it has asked for and nobody has answered is dropped.",
    yes: "End it",
    busy: "Ending…",
    no: (name: string) => `Keep ${name}`,
  },
  endKey: {
    trigger: "End this key",
    ask: (when: string, newest: boolean) =>
      newest ? `End the newest key, made ${when}?` : `End the key made ${when}?`,
    stops: "Whatever uses this key can do nothing from now on.",
    others: "Keys that it made for other agents go on. To stop those too, end the agent.",
    yes: "End the key",
    busy: "Ending…",
    no: "Keep the key",
  },
  /** At the top of an agent with more than one key that works: the old one is what to see to. */
  old: {
    title: (n: number) => (n === 1 ? "The old key still works" : `${n} older keys still work`),
    next: (agent: string, n: number) =>
      n === 1
        ? `When ${agent} has the new one, end the old one.`
        : `When ${agent} has the newest one, end the older ones.`,
    which: (made: string, used: string | null) =>
      `Made ${made}, ${used === null ? "never used" : `last used ${used}`}.`,
    end: (n: number) => (n === 1 ? "End the old key" : "End the older keys"),
    ask: (n: number) => `End the ${n} older keys?`,
    stops: "Whatever still uses one of them can do nothing from now on.",
    yes: (n: number) => (n === 1 ? "End the key" : "End the keys"),
    no: (n: number) => (n === 1 ? "Keep the key" : "Keep the keys"),
  },
  over: (date: string) =>
    `This agent ended on ${date}. An agent ends for good. For the same work, add a new one.`,
  only: "Only an admin changes this.",
  above: "Only an owner changes this agent.",
} as const;
