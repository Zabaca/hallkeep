/** The letters and digits alone, so that no capital, space or hyphen hides a name. */
const letters = (text: string) => text.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

/** Those whose name has what was typed, apart by whether they can be added. */
export const found = <T extends { name: string; title: string; cannot: string | null }>(
  all: readonly T[],
  typed: string,
) => {
  const wanted = letters(typed);
  const matching = all.filter(
    (one) => letters(one.title).includes(wanted) || letters(one.name).includes(wanted),
  );
  return {
    offered: matching.filter((one) => one.cannot === null),
    not: matching.filter((one) => one.cannot !== null),
  };
};
