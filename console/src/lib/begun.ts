// Whether somebody has begun to type. An answer that comes late may put the focus where it is about, but
// not when they are in a field by then: what they go on typing, such as a password, would stand in another.

const typed = "input:not([type=checkbox], [type=radio]), textarea, select, [contenteditable]";
let last = Number.NEGATIVE_INFINITY;

for (const event of ["focusin", "input"]) {
  document.addEventListener(
    event,
    ({ target }) => {
      if (target instanceof Element && target.matches(typed)) last = performance.now();
    },
    true,
  );
}

/** Whether they came to a field or typed in one after `since`, which is by `performance.now`. */
export const hasBegun = (since: number): boolean => last > since;
