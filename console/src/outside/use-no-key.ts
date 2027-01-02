import { useState } from "react";
import { mayBeKey } from "./pasted.ts";

/**
 * For the fields of a form that is kept in the browser until it is saved: what may be a private key is not taken into
 * one, so that it is in no draft and is never sent.
 */
export const useNoKey = () => {
  const [wasKey, setWasKey] = useState(false);
  const noKey = <T extends { onChange: (value: string) => void }>(field: T): T => ({
    ...field,
    onChange: (value: string) => {
      const isKey = mayBeKey(value);
      setWasKey(isKey);
      if (!isKey) field.onChange(value);
    },
  });
  return { wasKey, noKey };
};
