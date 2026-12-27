import { useCallback, useState } from "react";
import { useOrganization } from "../api/organization.ts";
import { keepDraft, keptDraft } from "./kept.ts";

/**
 * A choice or a line that no `useSaving` or `useAdding` holds, kept as their drafts are: it is there
 * again after signing in. Empty is nothing kept. Never a secret.
 */
export const useKept = (name: string): [string, (value: string) => void] => {
  const organization = useOrganization();
  const [value, setValue] = useState(() => {
    const now = keptDraft(organization, name)["value"]?.now;
    return typeof now === "string" ? now : "";
  });
  const set = useCallback(
    (next: string) => {
      setValue(next);
      keepDraft(organization, name, next === "" ? {} : { value: { was: "", now: next } });
    },
    [organization, name],
  );
  return [value, set];
};

/**
 * Whether something of these was filled in and not saved when the part was opened, as after signing
 * in. What is folded away is opened then, or what was typed would seem to be gone.
 */
export const useWasKept = (...names: string[]): boolean => {
  const organization = useOrganization();
  const [was] = useState(() =>
    names.some((name) => Object.keys(keptDraft(organization, name)).length > 0),
  );
  return was;
};
