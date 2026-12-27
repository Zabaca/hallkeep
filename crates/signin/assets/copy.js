// Shows the button that copies the key of a second step, where the browser lets a page do that.

const button = document.querySelector("[data-copies]");
const said = document.querySelector("[data-copied]");
const text = document.querySelector("code.secret");

button.hidden = !navigator.clipboard;
button.addEventListener("click", async () => {
  try {
    // The spaces are for whoever reads it.
    await navigator.clipboard.writeText(text.textContent.replaceAll(" ", ""));
    said.textContent = "It is copied.";
  } catch {
    getSelection().selectAllChildren(text);
    said.textContent = "Your browser did not copy it. It is selected, so copy it yourself.";
  }
});
