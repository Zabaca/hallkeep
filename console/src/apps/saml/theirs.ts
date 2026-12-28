/** What an app's own file says of itself, as the blanks of a template that ask for it. */
export const filledFrom = (
  blanks: readonly string[],
  said: { id: string; addresses: readonly { address: string }[] },
): Record<string, string> => {
  const addresses = said.addresses.map((one) => one.address);
  const values: [string, string | undefined][] = [
    ["entity_id", said.id],
    ["acs_address", addresses[0]],
    // All of them, the usual one first.
    ["acs_addresses", addresses.length === 0 ? undefined : addresses.join("\n")],
  ];
  return Object.fromEntries(
    values.filter(
      (one): one is [string, string] => blanks.includes(one[0]) && one[1] !== undefined,
    ),
  );
};

/** Whether a file of this kind has anything to say for these blanks. */
export const hasTheirs = (blanks: readonly string[]): boolean => blanks.includes("entity_id");

/** What was pasted: the file itself begins with a tag, and anything else is where it is. */
export const asAsked = (pasted: string): { text: string } | { address: string } => {
  const trimmed = pasted.trim();
  return trimmed.startsWith("<") ? { text: trimmed } : { address: trimmed };
};
