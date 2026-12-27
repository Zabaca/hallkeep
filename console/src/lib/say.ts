/*
 * What a screen reader speaks up by itself. It hears a live region when the words in it change, and
 * mostly says nothing of one that arrives with its words. So there is one, there from the start, for
 * what comes on the screen already worded.
 */

const region = document.createElement("div");
region.setAttribute("role", "log");
region.className = "visually-hidden";
// React Aria leaves this in reach while a dialog or a list is over the page.
region.setAttribute("data-react-aria-top-layer", "true");
document.body.append(region);

/** Long enough to have been spoken. */
const KEPT = 7_000;

export const say = (words: string) => {
  if ([...region.children].some((line) => line.textContent === words)) return;
  const line = document.createElement("p");
  line.textContent = words;
  region.append(line);
  setTimeout(() => line.remove(), KEPT);
};
