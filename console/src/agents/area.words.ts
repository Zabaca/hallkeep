export const words = {
  title: "Agents",
  agent: "Agent",
  adding: "Add an agent",
  addingWords: "agent key api script program bot mcp ai assistant automation connect",
  newKey: "A new key",
  /** What it does, in a few words, for a line of a list. */
  short: {
    nothing: "Does nothing now",
    reads: "Only reads",
    recovers: "Reads, and starts recoveries",
    changes: "Changes things",
    all: "Changes everything",
  },
  told: {
    agent_added: "added the agent {agent} with the role {role}",
    key_made: "made a key for the agent {agent}",
    key_ended: "ended a key of the agent {agent}",
  },
  fixes: {
    agent_has_another_role: "Give it a name that no agent has.",
    key_maker_gone: "Make it again from your own sign-in.",
    agent_not_found: "Add an agent.",
  },
} as const;
