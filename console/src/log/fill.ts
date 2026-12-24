/** Puts what belongs there in the place of each `{name}`. Nothing when one of them is missing. */
export const fill = <T>(
  text: string,
  named: Record<string, T | undefined>,
): (T | string)[] | undefined => {
  const parts = text.split(/\{(\w+)\}/).map((part, at) => (at % 2 === 0 ? part : named[part]));
  return parts.some((part) => part === undefined) ? undefined : (parts as (T | string)[]);
};
