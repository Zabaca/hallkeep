// Sends the answer to the app at once. Without it there is the button.

// A page that a browser shows again on the way back does not send its answer a second time: the app refuses it.
const [visit] = performance.getEntriesByType("navigation");
if (visit?.type !== "back_forward") document.querySelector("form[data-answer]")?.submit();
