/** The letters and digits alone, so that no capital, space or hyphen hides a name. */
const letters = (text: string) => text.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

type Known = {
  name: string;
  title: string;
  cannot: string | null;
  connects_with: string | null;
};

/** Those whose name has what was typed, apart by whether they can be added here. */
export const found = <T extends Known>(all: readonly T[], typed: string) => {
  const wanted = letters(typed);
  const matching = all.filter(
    (one) => letters(one.title).includes(wanted) || letters(one.name).includes(wanted),
  );
  // The console has no form for an app with SAML.
  const here = (one: T) => one.cannot === null && one.connects_with !== "saml";
  return {
    offered: matching.filter(here),
    not: matching.filter((one) => !here(one)),
  };
};
