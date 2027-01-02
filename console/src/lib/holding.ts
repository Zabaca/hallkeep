/*
 * Something on the page that is gone once the page is, such as a secret nobody has saved yet, holds
 * it: whoever wants to go somewhere else in the console is asked first. The browser asks by itself
 * when the whole tab is closed, if the part listens for that too.
 */

type Ask = (go: () => void) => void;

const holders: Ask[] = [];

/** Holds the page until what comes back is called. `ask` is given the way on, for whoever insists. */
export const hold = (ask: Ask): (() => void) => {
  holders.push(ask);
  return () => {
    const at = holders.indexOf(ask);
    if (at !== -1) holders.splice(at, 1);
  };
};

export const isHeld = (): boolean => holders.length > 0;

const forgetters: (() => void)[] = [];

/** `forget` is called when whoever was asked goes on without what held the page. */
export const whenLeft = (forget: () => void): void => {
  forgetters.push(forget);
};

/** They go on without it. What was kept in memory for them to save is forgotten. */
export const left = (): void => {
  for (const forget of forgetters) forget();
};

/** Goes on, or asks first. Everything that changes the address inside the console goes through it. */
export const unlessHeld = (go: () => void): void => {
  const ask = holders.at(-1);
  if (ask === undefined) go();
  else ask(go);
};
