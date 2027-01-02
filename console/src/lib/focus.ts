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

/*
 * What has the focus can go: the button of what was removed, its row, the whole thing beside the list. The browser
 * then leaves the focus on the page's body. It goes instead to the nearest part around it that is still there and takes
 * it. Nothing in a dialog is kept as where they were: the dialog sees to its own, and goes back to what opened it.
 */
let last: Element | undefined;
let around: Element[] = [];
let looking: ReturnType<typeof setTimeout> | undefined;

const inDialog = (at: Element) => at.closest("[role=dialog], [role=alertdialog]") !== null;

on("focusin", ({ target }) => {
  if (!(target instanceof Element) || inDialog(target)) return;
  last = target;
  around = [];
  for (let at = target.parentElement; at !== null; at = at.parentElement) around.push(at);
});
// Who presses beside everything has left it there themselves. A press on what has the focus leaves it where it is.
on("pointerdown", ({ target }) => {
  if (target instanceof Element && !inDialog(target) && !last?.contains(target)) last = undefined;
});

new MutationObserver(() => {
  if (last === undefined || last.isConnected || looking !== undefined) return;
  // A dialog that closes gives the focus back a frame later: only what it leaves is taken up.
  looking = setTimeout(() => {
    looking = undefined;
    if (last?.isConnected !== false || document.activeElement !== document.body) return;
    const still = around.find((one) => one.isConnected && one.matches("[tabindex]"));
    moveFocus((still as HTMLElement | undefined) ?? document.getElementById("main"), {
      preventScroll: true,
    });
  }, 100);
}).observe(document.documentElement, { childList: true, subtree: true });

/** Whether they are in a field, and came to it or typed in it after they last pressed something. */
export const isTyping = (): boolean => isField(document.activeElement) && typed > pressed;

/** Moves the focus there, unless they type. */
export const moveFocus = (to: HTMLElement | null | undefined, options?: FocusOptions): void => {
  if (to == null || isTyping()) return;
  to.focus(options);
  // Into a field too, it was the page and not they who went there.
  press();
};
