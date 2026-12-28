// Puts the cursor where the page marks it with data-focus, once, for whoever has not begun. The attribute
// autofocus does that in Safari only when the styles are there, also to somebody who types in another field
// by then: a password would go on in the field of the address, for everybody to read.

// In a block of its own, because the names of all scripts of a page are one list.
{
  const isTyped = (field) => field.value !== field.defaultValue;
  const fields = [...document.querySelectorAll("input:not([type=hidden]), textarea")];
  if (document.activeElement === document.body && !fields.some(isTyped)) {
    document.querySelector("[data-focus]")?.focus();
  }
}
