const wordsOf = (text: string) =>
  text
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean);

/** Whether each word that was typed begins a word of the text. */
export const matches = (typed: string, text: string): boolean => {
  const there = wordsOf(text);
  const asked = wordsOf(typed);
  return asked.length > 0 && asked.every((one) => there.some((word) => word.startsWith(one)));
};

/** A number that somebody was shown when something went wrong, as they may type it. */
export const isReference = (typed: string): boolean =>
  /^[0-9a-z]{4}-?[0-9a-z]{4}$/i.test(typed.trim());
