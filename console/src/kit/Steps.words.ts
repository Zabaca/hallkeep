export const words = {
  what: "the test sign-in",
  none: "No test sign-in has been run",
  state: { ok: "Passed", stopped: "Stopped here", not: "Not reached", running: "Running" },
  notReached: (text: string) => `Not reached: ${text}`,
  exchange: "What was sent and what came back",
  sent: "Sent",
  received: "Came back",
} as const;
