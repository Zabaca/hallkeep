/*
 * The one place that moves the focus, and the one rule for it: nobody who has gone on typing is moved.
 * What a press brings about can take a while. Whoever is in a field by then would type the rest elsewhere:
 * into nothing, or, of a password, into a field where it can be read.
 */

const typedIn = "input:not([type=checkbox], [type=radio]), textarea, select, [contenteditable]";

const isField = (at: EventTarget | null): boolean => at instanceof Element && at.matches(typedIn);

/** Counts what they do. Two of them can have the same time. */
let count = 0;
let pressed = 0;
let typed = 0;

const press = () => {
  count += 1;
  pressed = count;
};

const on = <K extends keyof DocumentEventMap>(kind: K, act: (event: DocumentEventMap[K]) => void) =>
  document.addEventListener(kind, act, true);

on("click", ({ target }) => {
  if (!isField(target)) press();
});
on("keydown", ({ key }) => {
  if (key === "Enter") press();
});
for (const kind of ["focusin", "input"] as const) {
  on(kind, ({ target }) => {
    if (!isField(target)) return;
    count += 1;
    typed = count;
  });
}

/** Whether they are in a field, and came to it or typed in it after they last pressed something. */
export const isTyping = (): boolean => isField(document.activeElement) && typed > pressed;

/** Moves the focus there, unless they type. */
export const moveFocus = (to: HTMLElement | null | undefined, options?: FocusOptions): void => {
  if (to == null || isTyping()) return;
  to.focus(options);
  // Into a field too, it was the page and not they who went there.
  press();
};
