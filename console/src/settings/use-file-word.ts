import { useState } from "react";
import type { Got } from "../api/client.ts";

/**
 * What the API says beside a change when a configuration file sets what was changed: that the file
 * changes it back. Kept to be shown after saving.
 */
export const useFileWord = () => {
  const [word, setWord] = useState<string>();
  const heard = <T>(got: Got<T>): Got<T> => {
    setWord(got.warning);
    return got;
  };
  return { word, heard };
};
